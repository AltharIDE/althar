//! `primitives/MergeFeel`: what a merge feels like on the card it is merged from (the thread's small change, a change
//! on Outputs, a board card), and `feel.ts`, the part every merge shares. It watches where the card says its merge
//! stands and plays each step as it comes: Merge itself answers the press ([`crate::primitives::MergeButton`]);
//! going into the queue, the pressed Merge gathers into a dot that goes up into what in the card says so; landing,
//! that fills from smaller with a small burst, and the card gives a pixel and a half, loud only for the first of many.
//! Only what changes while the card is drawn plays: a card first drawn merged, or in its queue, is still. A board card
//! goes to At work the moment its Merge is pressed: the card it is there, merging as it comes, rings for that press
//! ([`take_press`]). With less motion, nothing travels, grows or bursts: what comes and goes fades.
//!
//! The web finds in its card where Merge was (`data-merge`) and where its merge now stands (`data-merge-target`); a
//! native card says so as it draws them, through its [`MergeFeel`]:
//!
//! ```ignore
//! let feel = MergeFeel::new(("feel", id), stage).ring_card(true);
//! let merge = feel.merge(MergeButton::new("merge")…, Some(MergeLook::signal(cx)), window, cx);
//! let knot = feel.target(MergeTarget::Knot, knot, window, cx);
//! feel.card(div().child(merge).child(knot), window, cx)
//! ```
//!
//! `card` puts the layer the marks are drawn on last in it, over it and of its size, keeps the card as tall as it was
//! while the pointer is on it (`holdHeight`), and gives it its thump; `felt` does so for a card of the kit's sheets that
//! holds the layer itself. Merge is found where a [`crate::primitives::MergeButton`] in the card was drawn, unless the
//! card says it (`merge`). Where GPUI differs: a ring's and the gathering Merge's stretch is drawn as their boxes
//! rather than scaled (the ring's 1.5px border stays 1.5px); a landing's burst leaves the middle of what it lands
//! in, where the web's leaves a words target's icon; the check inside the target draws in as the target draws it, not
//! here; and a board card that travels between lanes rings where it is drawn, as the native ListMotion draws the
//! card itself (the web waits for its copy to arrive).

use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
    time::{Duration, Instant},
};

use althar_tokens::{self as tokens, motion::spring_easing};
use gpui_kit::{
    AnyElement, App, AvailableSpace, BorderStyle, Bounds, ElementId, Entity, Global, Hsla,
    IntoElement, ParentElement, Pixels, Point, RenderOnce, Styled, Window, canvas, canvas_again,
    div, point, px, quad, size,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    css::El,
    motion::{self, Moved, Transform, moved},
    observe::{self, ObservePart as _},
    primitives::{
        merge_button::{GIVES, merge_in, paint_check},
        ring, take_press,
    },
    theme::colour,
};

/// Where a card's merge stands, as its feel reads it; `None` where nothing is the person's to merge yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeFeelStage {
    Ready,
    Merging,
    Queued,
    Merged,
}

/// What in the card says where its merge stands (`data-merge-target`): a stop's knot, or words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeTarget {
    #[default]
    Knot,
    Words,
}

/// How the pressed Merge looked, to gather it into a dot after it has gone: its fill, its ink and its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MergeLook {
    pub background: Hsla,
    pub color: Hsla,
    pub radius: f32,
}

impl MergeLook {
    /// The signal Merge's own (feel.ts's `SIGNAL`).
    pub fn signal(cx: &App) -> MergeLook {
        let theme = cx.theme().tokens;
        MergeLook {
            background: colour(theme.signal_fill),
            color: colour(theme.on_signal),
            radius: 6.,
        }
    }
}

/// How far a ring spreads past the card it rings.
const SPREAD_CARD: f32 = 7.;
const SPREAD: Duration = Duration::from_millis(520);
const GATHER: Duration = Duration::from_millis(200);
const FADE_OUT: Duration = Duration::from_millis(160);
const FADE_IN: Duration = Duration::from_millis(200);
const ARRIVE_WORDS: Duration = Duration::from_millis(260);
const ARRIVE_KNOT: Duration = Duration::from_millis(380);
const THUMP: Duration = Duration::from_millis(420);
/// Words kept out of sight while the dot goes to them, at most.
const HELD: Duration = Duration::from_millis(3000);
/// How long a burst's marks may run, past their delay.
const BURST: Duration = Duration::from_millis(700);

/// Going up into its place: the kit's `--move`, a touch slower.
fn fly() -> tokens::motion::SpringEasing {
    spring_easing(0.36, 0.84, 32)
}

/// What arrives settles: a stop filling, words landing.
fn pop() -> tokens::motion::SpringEasing {
    spring_easing(0.34, 0.55, 32)
}

/// When the dot is there: most of the way in, well before the spring has settled, after the gathering.
fn arrives_after(reduce: bool) -> Duration {
    match reduce {
        true => Duration::ZERO,
        false => GATHER + fly().duration.mul_f32(0.42),
    }
}

fn eased(elapsed: Duration, over: Duration) -> f32 {
    tokens::EASE_OUT.sample((elapsed.as_secs_f32() / over.as_secs_f32()).clamp(0., 1.))
}

/// The window's own spell of landings, every card's together (feel.ts's `landing`).
#[derive(Default)]
struct Spell(Landings);

impl Global for Spell {}

/// What it saw of the card while Merge was there to press: where Merge was, how it looked, and how tall the card was.
#[derive(Clone, Copy, Debug)]
struct Seen {
    from: Option<Bounds<Pixels>>,
    look: Option<MergeLook>,
    height: Pixels,
}

/// A step it plays, from when it started.
#[derive(Clone, Debug)]
enum Play {
    /// A ring spreads round the whole card.
    Ring,
    /// The pressed Merge gathers into a dot that goes up into where the merge stands, then `then`.
    Flight {
        from: Bounds<Pixels>,
        look: MergeLook,
        then: Then,
        done: bool,
    },
    /// The words that say where it stands, kept out of sight until the dot comes.
    Held,
    /// Where it stands answers the dot: a knot gives a tick; words come in from where it came.
    Arrive,
    /// It landed: where it stands fills, from smaller to a hair past and still.
    Land { loud: bool, delay: Duration },
    /// A few marks thrown out from where it landed, and the card's thump.
    Burst { delay: Duration, seed: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Then {
    Arrive,
    Land,
}

/// A change of stage not yet played, for want of knowing whether the card draws a target this frame.
#[derive(Clone, Copy, Debug)]
struct Change {
    before: MergeFeelStage,
    stage: MergeFeelStage,
    seen: Option<Seen>,
}

/// What a card's feel keeps across frames.
#[derive(Default)]
struct Kept {
    /// The stage last seen; `None` until it has seen the card once.
    was: Option<Option<MergeFeelStage>>,
    seen: Option<Seen>,
    change: Option<Change>,
    /// Where Merge, the target and the card were last drawn.
    merge: Option<(Bounds<Pixels>, Option<MergeLook>)>,
    target: Option<(Bounds<Pixels>, MergeTarget)>,
    card: Option<Bounds<Pixels>>,
    /// Whether the pointer is on the card.
    pointed: bool,
    /// The window's room, for whether the card is in view.
    viewport: gpui_kit::Size<Pixels>,
    /// The height the card is kept at while the pointer is on it.
    held: Option<Pixels>,
    plays: Vec<(Instant, Play)>,
    seed: u32,
}

#[cfg(test)]
thread_local! {
    /// What every card has played, by name, for a test (a thread of its own) to read.
    static PLAYED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Kept {
    fn push(&mut self, (at, play): (Instant, Play)) {
        #[cfg(test)]
        PLAYED.with_borrow_mut(|played| {
            played.push(match play {
                Play::Ring => "ring",
                Play::Flight { .. } => "flight",
                Play::Held => "held",
                Play::Arrive => "arrive",
                Play::Land { loud: true, .. } => "land loud",
                Play::Land { .. } => "land",
                Play::Burst { .. } => "burst",
            })
        });
        self.plays.push((at, play));
    }

    /// The stage as the card draws it now: a change is noted, to play once it is known whether a target is drawn.
    fn observe(&mut self, stage: Option<MergeFeelStage>, rings: bool, now: Instant) {
        let before = self.was.replace(stage);
        match (before, stage) {
            // Come merging, as a board card to At work from where its Merge was pressed: it answers that press.
            (None, Some(MergeFeelStage::Merging)) => {
                if rings && take_press(now) {
                    self.push((now, Play::Ring));
                }
            }
            (Some(before), stage) if before != stage => self.changed(before, stage, rings, now),
            _ => {}
        }
        match stage {
            Some(MergeFeelStage::Ready | MergeFeelStage::Merging) => {
                let before = self.seen;
                let merge = self.merge;
                let pressed = stage == Some(MergeFeelStage::Merging);
                self.seen = Some(Seen {
                    // Pressed, it is read as the press has it: given, before it springs back.
                    from: merge
                        .map(|(at, _)| match pressed {
                            true => given(at),
                            false => at,
                        })
                        .or(before.and_then(|seen| seen.from)),
                    look: before
                        .and_then(|seen| seen.look)
                        .or(merge.filter(|_| pressed).and_then(|(_, look)| look)),
                    height: self.card.map(|card| card.size.height).unwrap_or_default(),
                });
            }
            _ => self.seen = None,
        }
    }

    fn changed(
        &mut self,
        before: Option<MergeFeelStage>,
        stage: Option<MergeFeelStage>,
        rings: bool,
        now: Instant,
    ) {
        use MergeFeelStage::*;
        if let (Some(Merging), Some(Ready)) = (stage, before) {
            if rings && take_press(now) {
                self.push((now, Play::Ring));
            }
            return;
        }
        let Some(stage @ (Queued | Merged)) = stage else {
            self.held = None;
            return;
        };
        let Some(before) = before else {
            return;
        };
        let pressed = matches!(before, Ready | Merging);
        if !pressed && !(stage == Merged && before == Queued) {
            return;
        }
        if pressed && let Some(seen) = self.seen {
            self.hold(seen.height);
        }
        self.change = Some(Change {
            before,
            stage,
            seen: self.seen,
        });
    }

    /// Keeps the card as tall as it was while the pointer is on it, so what went from it doesn't pull the rest up
    /// under the pointer; it lets go as the pointer leaves (the layer watches).
    fn hold(&mut self, height: Pixels) {
        if self.pointed {
            self.held = Some(height);
        }
    }

    /// Plays the change noted, knowing now whether the card draws a target (`kind`).
    fn play(&mut self, kind: Option<MergeTarget>, reduce: bool, now: Instant, cx: &mut App) {
        let Some(change) = self.change.take() else {
            return;
        };
        let pressed = matches!(
            change.before,
            MergeFeelStage::Ready | MergeFeelStage::Merging
        );
        let from = change.seen.and_then(|seen| seen.from);
        let (Some(kind), true, Some(from)) = (kind, pressed, from) else {
            if change.stage == MergeFeelStage::Queued && kind.is_some() {
                self.push((now, Play::Arrive));
            }
            if change.stage == MergeFeelStage::Merged && kind.is_some() {
                self.land(reduce, now, cx);
            }
            return;
        };
        if kind == MergeTarget::Words && change.stage == MergeFeelStage::Queued {
            self.push((now, Play::Held));
        }
        let look = change
            .seen
            .and_then(|seen| seen.look)
            .unwrap_or_else(|| MergeLook {
                radius: if f32::from(from.size.height) > 26. {
                    7.
                } else {
                    6.
                },
                ..MergeLook::signal(cx)
            });
        let then = match change.stage {
            MergeFeelStage::Queued => Then::Arrive,
            _ => Then::Land,
        };
        self.push((
            now,
            Play::Flight {
                from,
                look,
                then,
                done: false,
            },
        ));
        self.tick(reduce, now, cx);
    }

    fn land(&mut self, reduce: bool, now: Instant, cx: &mut App) {
        let seen = self.card.is_some_and(|card| in_view(card, self.viewport));
        let landing = cx.default_global::<Spell>().0.land(now, seen);
        self.push((
            now,
            Play::Land {
                loud: landing.loud,
                delay: landing.delay,
            },
        ));
        if landing.loud && !reduce {
            self.seed = self.seed.wrapping_add(1);
            self.push((
                now,
                Play::Burst {
                    delay: landing.delay,
                    seed: self.seed,
                },
            ));
        }
    }

    /// Plays what a flight's arrival starts, and forgets what has played.
    fn tick(&mut self, reduce: bool, now: Instant, cx: &mut App) {
        let mut arrived = Vec::new();
        for (start, play) in &mut self.plays {
            if let Play::Flight { then, done, .. } = play
                && !*done
                && now.saturating_duration_since(*start) >= arrives_after(reduce)
            {
                *done = true;
                // From the frame that sees it there, as the web's own animations start.
                arrived.push((now, *then));
            }
        }
        for (at, then) in arrived {
            match then {
                Then::Arrive => {
                    self.plays.retain(|(_, play)| !matches!(play, Play::Held));
                    self.push((at, Play::Arrive));
                }
                Then::Land => self.land(reduce, at, cx),
            }
        }
        let fly = fly().duration;
        let pop = pop().duration;
        self.plays.retain(|(start, play)| {
            let since = now.saturating_duration_since(*start);
            since
                < match play {
                    Play::Ring => SPREAD,
                    Play::Flight { .. } => match reduce {
                        true => FADE_OUT,
                        false => GATHER + fly + FADE_OUT,
                    },
                    Play::Held => HELD,
                    Play::Arrive => ARRIVE_KNOT,
                    Play::Land { delay, .. } => *delay + pop.max(FADE_IN),
                    Play::Burst { delay, .. } => *delay + BURST.max(THUMP),
                }
        });
    }

    /// The target, drawn as what plays on it says now.
    fn target_transform(&self, kind: MergeTarget, reduce: bool, now: Instant) -> Transform {
        let mut transform = Transform::NONE;
        for (start, play) in &self.plays {
            let since = now.saturating_duration_since(*start);
            match play {
                Play::Held => transform.opacity = 0.,
                Play::Arrive => match (kind, reduce) {
                    (MergeTarget::Words, false) => {
                        let at = eased(since, ARRIVE_WORDS);
                        transform.dx = -5. * (1. - at);
                        transform.opacity = at;
                    }
                    (MergeTarget::Words, true) => transform.opacity = eased(since, FADE_IN),
                    (MergeTarget::Knot, false) => {
                        // 1, 1.3 at 30% of the way, 1, on the curve across the whole.
                        let at = eased(since, ARRIVE_KNOT);
                        transform.scale = match at < 0.3 {
                            true => 1. + 0.3 * at / 0.3,
                            false => 1.3 - 0.3 * (at - 0.3) / 0.7,
                        };
                    }
                    (MergeTarget::Knot, true) => {}
                },
                Play::Land { loud, delay } => {
                    let since = since.saturating_sub(*delay);
                    if reduce {
                        transform.opacity = eased(since, FADE_IN);
                        continue;
                    }
                    let from = match (kind, loud) {
                        (MergeTarget::Words, _) => 0.86,
                        (_, true) => 0.3,
                        (_, false) => 0.5,
                    };
                    let pop = pop();
                    let at = pop.sample((since.as_secs_f32() / pop.duration.as_secs_f32()).min(1.));
                    transform.scale = motion::mix(from, 1., at);
                    transform.opacity = motion::mix(0.4, 1., at.min(1.));
                }
                _ => {}
            }
        }
        transform
    }

    /// How far the card gives under a loud landing: down a pixel and a half and back.
    fn thump(&self, now: Instant) -> f32 {
        self.plays
            .iter()
            .filter_map(|(start, play)| match play {
                Play::Burst { delay, .. } => {
                    let since = now.saturating_duration_since(*start + *delay);
                    let at = eased(since, THUMP);
                    (since < THUMP).then(|| match at < 0.16 {
                        true => 1.5 * at / 0.16,
                        false => 1.5 * (1. - (at - 0.16) / 0.84),
                    })
                }
                _ => None,
            })
            .sum()
    }
}

/// Merge as a press gives it, about its middle.
fn given(merge: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::centered_at(merge.center(), merge.size.map(|side| side * GIVES))
}

/// Whether a card is where the person can see it: some of it inside the window.
fn in_view(card: Bounds<Pixels>, viewport: gpui_kit::Size<Pixels>) -> bool {
    card.bottom() > Pixels::ZERO
        && card.top() < viewport.height
        && card.right() > Pixels::ZERO
        && card.left() < viewport.width
}

/// Plays a merge's steps over the card it is drawn in, last, as the card's merge moves through them:
/// `MergeFeel::new(id, stage)`, with `id` the card's own, stable across frames.
#[derive(Clone, IntoElement)]
pub struct MergeFeel {
    id: ElementId,
    stage: Option<MergeFeelStage>,
    ring_card: bool,
    /// What it keeps, found once a frame where the card first asks, so its parts and its layer, drawn deeper, share it.
    kept: Rc<OnceCell<Entity<Kept>>>,
}

impl MergeFeel {
    pub fn new(id: impl Into<ElementId>, stage: Option<MergeFeelStage>) -> MergeFeel {
        MergeFeel {
            id: id.into(),
            stage,
            ring_card: false,
            kept: Rc::default(),
        }
    }

    /// The press rings the whole card, as on a board card, whose strip is Merge across its width.
    pub fn ring_card(mut self, ring_card: bool) -> MergeFeel {
        self.ring_card = ring_card;
        self
    }

    fn kept(&self, window: &mut Window, cx: &mut App) -> Entity<Kept> {
        let kept = self
            .kept
            .get_or_init(|| {
                window.use_keyed_state((self.id.clone(), "merge-feel"), cx, |_, _| Kept::default())
            })
            .clone();
        let (stage, rings, now) = (self.stage, self.ring_card, motion::now(cx));
        let (viewport, pointer) = (window.viewport_size(), window.mouse_position());
        kept.update(cx, |kept, _| {
            kept.viewport = viewport;
            kept.pointed =
                observe::pointer_is_real() && kept.card.is_some_and(|card| card.contains(&pointer));
            kept.observe(stage, rings, now);
        });
        kept
    }

    /// Merge, as the card draws it (`data-merge`): where it is, and `look`, how it looks once pressed, which the dot
    /// it gathers into takes (the signal Merge's where it is `None`).
    pub fn merge(
        &self,
        merge: impl IntoElement,
        look: Option<MergeLook>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let kept = self.kept(window, cx);
        div()
            .relative()
            .flex()
            .max_w_full()
            .child(merge)
            .child(
                canvas_again(
                    move |bounds, _, cx| {
                        kept.update(cx, |kept, _| kept.merge = Some((bounds, look)))
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    /// What in the card says where its merge stands (`data-merge-target`), drawn as what plays on it says.
    pub fn target(
        &self,
        kind: MergeTarget,
        target: impl IntoElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let kept = self.kept(window, cx);
        let (reduce, now) = (motion::reduced_motion(cx), motion::now(cx));
        kept.update(cx, |kept, cx| {
            kept.play(Some(kind), reduce, now, cx);
            kept.tick(reduce, now, cx);
        });
        let transform = kept.read(cx).target_transform(kind, reduce, now);
        if !kept.read(cx).plays.is_empty() {
            window.request_animation_frame();
        }
        let measured = div().relative().flex().child(target).child(
            canvas_again(
                move |bounds, _, cx| kept.update(cx, |kept, _| kept.target = Some((bounds, kind))),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        moved(measured, transform).into_any_element()
    }

    /// A card of the kit's own sheets, which holds the layer itself (`self`, its last child), by its class `name`: kept
    /// as tall as it was while the pointer is on it, and giving under a loud landing.
    pub fn felt(
        &self,
        name: &'static str,
        card: El,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let kept = self.kept(window, cx);
        let kept = kept.read(cx);
        let (held, dy, plays) = (
            kept.held,
            kept.thump(motion::now(cx)),
            !kept.plays.is_empty(),
        );
        let card = match held {
            Some(held) => card.style("min-height", format!("{}px", f32::from(held))),
            None => card,
        };
        // On the web a merge's feel sets the card's own style as it goes: what sizes it then is the card's own.
        let feels = held.is_some() || plays || self.stage == Some(MergeFeelStage::Merging);
        observe::say(observe::Said {
            moves: Some(observe::Moves {
                shift: [0., dy, 0., 0.],
                ran: feels,
                sized: feels,
                ..observe::Moves::default()
            }),
            ..observe::Said::default()
        });
        let card = card.into_any_element().part(name);
        observe::unsay();
        Moved::new(card.into_any_element(), point(px(0.), px(dy)), 1.).into_any_element()
    }

    /// The card, with the layer its merge is felt on put last in it: kept as tall as it was while the pointer is on
    /// it, and giving under a loud landing.
    pub fn card<E>(self, card: E, window: &mut Window, cx: &mut App) -> AnyElement
    where
        E: ParentElement + Styled + IntoElement,
    {
        let kept = self.kept(window, cx);
        let (held, dy) = {
            let kept = kept.read(cx);
            (kept.held, kept.thump(motion::now(cx)))
        };
        let mut card = card.relative();
        if let Some(held) = held {
            card = card.min_h(held);
        }
        moved(card.child(self), Transform::by(0., dy)).into_any_element()
    }
}

impl RenderOnce for MergeFeel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = self.kept(window, cx);
        let theme = cx.theme().tokens;
        let ink = [
            colour(theme.signal),
            colour(theme.ok),
            colour(theme.t_1),
            colour(theme.signal),
            colour(theme.ok),
        ];
        let ring_ink = colour(theme.signal);
        canvas_again(
            move |bounds, window, cx| {
                let (reduce, now) = (motion::reduced_motion(cx), motion::now(cx));
                let merge = merge_in(bounds, cx);
                // No target drawn this frame: what changed plays without one.
                let (plays, target) = kept.update(cx, |kept, cx| {
                    kept.card = Some(bounds);
                    if let Some(merge) = merge {
                        kept.merge = Some((merge, kept.merge.and_then(|(_, look)| look)));
                    }
                    kept.play(None, reduce, now, cx);
                    kept.tick(reduce, now, cx);
                    if kept.held.is_some() && !bounds.contains(&window.mouse_position()) {
                        kept.held = None;
                        window.refresh();
                    }
                    (kept.plays.clone(), kept.target)
                });
                if !plays.is_empty() {
                    window.request_animation_frame();
                }
                let marks: Vec<AnyElement> = (plays.iter())
                    .filter_map(|(start, play)| {
                        let since = now.saturating_duration_since(*start);
                        match play {
                            Play::Ring if !reduce => {
                                Some(ring_mark(bounds, since, ring_ink, window, cx))
                            }
                            Play::Flight { from, look, .. } if !reduce => {
                                dot_mark(*from, *look, target, since, window, cx)
                            }
                            Play::Burst { delay, seed } => {
                                let (target, kind) = target?;
                                let (delay, seed, at) = (*delay, *seed, target.center());
                                let reach = match kind {
                                    MergeTarget::Words => 20.,
                                    MergeTarget::Knot => 22.,
                                };
                                let marks = canvas(
                                    |_, _, _| {},
                                    move |_, _, window, _| {
                                        paint_burst(at, reach, since, delay, seed, &ink, window)
                                    },
                                );
                                Some(mark(marks.size_full().part("spark"), target, window, cx))
                            }
                            _ => None,
                        }
                    })
                    .collect();
                (marks, plays, target, reduce, now)
            },
            move |_, (marks, plays, target, reduce, now), window, cx| {
                for (start, play) in plays {
                    let since = now.saturating_duration_since(start);
                    if let Play::Flight { from, look, .. } = play {
                        paint_gathering(from, look, target, since, reduce, window);
                    }
                }
                for mut mark in marks {
                    mark.paint(window, cx);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// A mark over the card, where it is in the window.
fn mark(
    mark: impl IntoElement,
    at: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut mark = mark.into_any_element();
    mark.prepaint_as_root(at.origin, at.size.map(AvailableSpace::Definite), window, cx);
    mark
}

/// A ring round the card, from its edge outward to `SPREAD_CARD` past it, fading as it goes.
fn ring_mark(
    card: Bounds<Pixels>,
    since: Duration,
    ink: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let at = eased(since, SPREAD);
    let bounds = card.dilate(px(SPREAD_CARD * at));
    let ring = div()
        .w(bounds.size.width)
        .h(bounds.size.height)
        .rounded(px(tokens::R_LG + SPREAD_CARD * at))
        .border(px(1.5))
        .border_color(ink)
        .opacity(0.85 * (1. - at));
    mark(ring.part("ring"), bounds, window, cx)
}

/// Where a flight goes: what it aims at, and where in the pressed Merge it gathers, across it.
struct Way {
    aim: Option<(f32, f32, f32)>,
    /// How big across the dot is as it gathers.
    dot: f32,
    at: f32,
}

fn way(from: Bounds<Pixels>, target: Option<(Bounds<Pixels>, MergeTarget)>) -> Way {
    let (w, h) = (f32::from(from.size.width), f32::from(from.size.height));
    let dot = (h - 4.).clamp(8., 22.);
    let aim = target.map(|(b, kind)| {
        let middle = f32::from(b.center().y);
        match kind {
            MergeTarget::Words => (f32::from(b.origin.x) + 4., middle, 8.),
            MergeTarget::Knot => (
                f32::from(b.center().x),
                middle,
                f32::from(b.size.width.min(b.size.height)).max(6.),
            ),
        }
    });
    // Under its place, where the button reaches there; else its middle.
    let at = aim.map_or(w / 2., |(to_x, _, _)| {
        let within = (to_x - f32::from(from.origin.x)).max(dot / 2. + 2.);
        within.min(w - dot / 2. - 2.)
    });
    Way { aim, dot, at }
}

/// The pressed Merge, where it was, gathering about a point of it to the dot's size, and gone; with less motion, it only
/// fades where it was.
fn paint_gathering(
    from: Bounds<Pixels>,
    look: MergeLook,
    target: Option<(Bounds<Pixels>, MergeTarget)>,
    since: Duration,
    reduce: bool,
    window: &mut Window,
) {
    if reduce {
        paint_ghost(from, look, 1. - eased(since, FADE_OUT), window);
        return;
    }
    if since >= GATHER {
        return;
    }
    let (w, h) = (f32::from(from.size.width), f32::from(from.size.height));
    let (x, y) = (f32::from(from.origin.x), f32::from(from.origin.y));
    let Way { dot, at, .. } = way(from, target);
    let g = eased(since, GATHER);
    let (sx, sy) = (motion::mix(1., dot / w, g), motion::mix(1., dot / h, g));
    let ghost = Bounds::new(
        point(px(x + at - at * sx), px(y + h / 2. * (1. - sy))),
        size(px(w * sx), px(h * sy)),
    );
    let look = MergeLook {
        radius: look.radius * sx.min(sy),
        ..look
    };
    paint_ghost(ghost, look, 1. - g, window);
}

/// The dot the pressed Merge gathers into: it grows in, goes up into where the merge stands, and fades as it gets there.
fn dot_mark(
    from: Bounds<Pixels>,
    look: MergeLook,
    target: Option<(Bounds<Pixels>, MergeTarget)>,
    since: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let Way { aim, dot, at } = way(from, target);
    let fly = fly();
    let appear = eased(since, GATHER);
    let flying = since.saturating_sub(GATHER);
    let mut centre = from.center();
    centre.x = from.origin.x + px(at);
    let mut scale = motion::mix(0.6, 1., appear);
    if let Some((to_x, to_y, to_size)) = aim
        && since >= GATHER
    {
        let p = fly.sample((flying.as_secs_f32() / fly.duration.as_secs_f32()).min(1.));
        centre.x += (px(to_x) - centre.x) * p;
        centre.y += (px(to_y) - centre.y) * p;
        scale = motion::mix(1., to_size / dot, p);
    }
    let fade_from = fly.duration.mul_f32(0.42);
    let opacity = appear * (1. - eased(flying.saturating_sub(fade_from), FADE_OUT));
    if opacity <= 0. {
        return None;
    }
    let start = point(from.origin.x + px(at), from.center().y);
    let by = centre - start;
    let made = div()
        .size(px(dot))
        .rounded_full()
        .bg(look.background)
        .opacity(opacity);
    observe::say(observe::Said {
        moves: Some(observe::Moves {
            opacity,
            scale,
            shift: [f32::from(by.x), f32::from(by.y), 0., 0.],
            ran: true,
            ..observe::Moves::default()
        }),
        ..observe::Said::default()
    });
    let made = made.part("dot");
    observe::unsay();
    let made = Moved::new(made.into_any_element(), by, scale);
    let bounds = Bounds::centered_at(start, size(px(dot), px(dot)));
    Some(mark(made, bounds, window, cx))
}

/// The pressed Merge drawn where it was: its fill, its corners, its check.
fn paint_ghost(bounds: Bounds<Pixels>, look: MergeLook, opacity: f32, window: &mut Window) {
    if opacity <= 0. {
        return;
    }
    window.paint_quad(quad(
        bounds,
        px(look.radius),
        look.background.opacity(look.background.a * opacity),
        px(0.),
        gpui_kit::transparent_black(),
        BorderStyle::Solid,
    ));
    let side = px(15.).min(bounds.size.width).min(bounds.size.height);
    let check = Bounds::new(
        bounds.center() - point(side / 2., side / 2.),
        size(side, side),
    );
    paint_check(
        check,
        1.,
        look.color.opacity(look.color.a * opacity),
        window,
    );
}

/// A few marks thrown out from a point and gone: strokes and dots, in violet, green and ink.
fn paint_burst(
    at: Point<Pixels>,
    reach: f32,
    since: Duration,
    delay: Duration,
    seed: u32,
    ink: &[Hsla; 5],
    window: &mut Window,
) {
    let Some(since) = since.checked_sub(delay) else {
        return;
    };
    let random = Cell::new(seed.wrapping_mul(2_654_435_761).max(1));
    // A small generator of its own, so a burst draws the same each frame it plays.
    let next = || {
        let mut x = random.get();
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        random.set(x);
        (x % 10_000) as f32 / 10_000.
    };
    let n = 11;
    for i in 0..n {
        let angle = (360. / n as f32 * i as f32 - 90. + (next() * 16. - 8.)).to_radians();
        let far = reach * (0.75 + next() * 0.45);
        let duration = Duration::from_millis(560 + (next() * 140.) as u64);
        let dot = i % 3 == 2;
        if since >= duration {
            continue;
        }
        let t = eased(since, duration);
        // 0: 6px out at 0.3 long; 0.45: 80% out, whole; 1: all the way, half long and gone.
        let (out, long, opacity) = match t < 0.45 {
            true => {
                let k = t / 0.45;
                (motion::mix(6., far * 0.8, k), motion::mix(0.3, 1., k), 1.)
            }
            false => {
                let k = (t - 0.45) / 0.55;
                (
                    motion::mix(far * 0.8, far, k),
                    motion::mix(1., 0.5, k),
                    1. - k,
                )
            }
        };
        let (w, h) = match dot {
            true => (3., 3.),
            false => (7., 1.75),
        };
        let (cos, sin) = (angle.cos(), angle.sin());
        let (x0, y0) = (f32::from(at.x), f32::from(at.y));
        let along = |d: f32, across: f32| {
            point(
                px(x0 + cos * d - sin * across),
                px(y0 + sin * d + cos * across),
            )
        };
        let length = w * long;
        let corners = [
            along(out, -h / 2.),
            along(out + length, -h / 2.),
            along(out + length, h / 2.),
            along(out, h / 2.),
        ];
        let colour = ink[i % ink.len()];
        ring::fill(&corners, colour.opacity(colour.a * opacity), window);
    }
}

/// Landings closer than this after another are quiet: one celebrates, the rest settle.
pub const CALM: Duration = Duration::from_millis(3000);
/// Landings this close together came in one read: they settle one after another, down the page.
pub const BATCH: Duration = Duration::from_millis(120);
/// How long each landing of one read waits after the one before it, for the first six.
pub const STAGGER: Duration = Duration::from_millis(90);

/// How a landing plays: in full or quietly, and after how long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    pub loud: bool,
    pub delay: Duration,
}

/// Whether each landing is loud, and how long it waits: the first seen after a quiet spell plays in full, those after
/// it settle quietly; those read at once settle one after another. One landing nobody can see is quiet and leaves the
/// spell as it was (feel.ts's `landings`).
#[derive(Clone, Debug, Default)]
pub struct Landings {
    last: Option<Instant>,
    start: Option<Instant>,
    read: u32,
}

impl Landings {
    pub fn new() -> Landings {
        Landings::default()
    }

    /// A landing at `at`, `seen` where its card is in view.
    pub fn land(&mut self, at: Instant, seen: bool) -> Landing {
        match self.start {
            Some(start) if at.saturating_duration_since(start) <= BATCH => self.read += 1,
            _ => {
                self.start = Some(at);
                self.read = 0;
            }
        }
        let delay = STAGGER * self.read.min(6);
        if !seen {
            return Landing { loud: false, delay };
        }
        let loud = self
            .last
            .is_none_or(|last| at.saturating_duration_since(last) > CALM);
        self.last = Some(at);
        Landing { loud, delay }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod plays {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, VisualTestContext, div, px};

    use super::{MergeFeel, MergeFeelStage, MergeTarget};
    use crate::harness::{after, app, open};
    use crate::primitives::merge_button::note_press;

    type Stage = Rc<Cell<Option<MergeFeelStage>>>;

    /// A card with Merge while it is there to press, and a knot where its merge stands.
    fn card(stage: Option<MergeFeelStage>) -> (Stage, &'static mut VisualTestContext) {
        let stage: Stage = Rc::new(Cell::new(stage));
        let app = Box::leak(Box::new(app()));
        let now = stage.clone();
        let cx = open(app, move |window, cx| {
            let feel = MergeFeel::new("card", now.get());
            let mut card = div().w(px(300.)).flex().flex_col().gap(px(8.));
            if matches!(
                now.get(),
                Some(MergeFeelStage::Ready | MergeFeelStage::Merging)
            ) {
                card = card.child(feel.merge(
                    div().w(px(90.)).h(px(28.)).child("Merge"),
                    None,
                    window,
                    cx,
                ));
            }
            card = card.child(feel.target(MergeTarget::Knot, div().size(px(10.)), window, cx));
            feel.card(card, window, cx)
        });
        (stage, cx)
    }

    fn played(_: &mut VisualTestContext) -> Vec<&'static str> {
        super::PLAYED.with_borrow(Clone::clone)
    }

    fn to(stage: MergeFeelStage, (now, cx): (&Stage, &mut VisualTestContext)) {
        now.set(Some(stage));
        after(Duration::from_millis(16), cx);
    }

    #[test]
    fn goes_up_as_a_dot_and_lands_with_a_burst_and_a_thump() {
        let (stage, cx) = card(Some(MergeFeelStage::Ready));
        after(Duration::from_millis(16), cx);
        to(MergeFeelStage::Merging, (&stage, cx));
        to(MergeFeelStage::Queued, (&stage, cx));
        assert_eq!(played(cx), ["flight"]);
        after(Duration::from_secs(1), cx);
        // The knot answers as the dot comes to it.
        assert_eq!(played(cx), ["flight", "arrive"]);
        to(MergeFeelStage::Merged, (&stage, cx));
        assert_eq!(played(cx), ["flight", "arrive", "land loud", "burst"]);
        after(Duration::from_secs(2), cx);
    }

    #[test]
    fn plays_nothing_for_a_card_that_opens_merged_or_in_its_queue() {
        for stage in [MergeFeelStage::Merged, MergeFeelStage::Queued] {
            super::PLAYED.with_borrow_mut(Vec::clear);
            let (_, cx) = card(Some(stage));
            after(Duration::from_secs(1), cx);
            assert!(played(cx).is_empty(), "{stage:?}");
        }
    }

    #[test]
    fn only_fades_with_less_motion() {
        let (stage, cx) = card(Some(MergeFeelStage::Ready));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        after(Duration::from_millis(16), cx);
        to(MergeFeelStage::Queued, (&stage, cx));
        after(Duration::from_secs(1), cx);
        to(MergeFeelStage::Merged, (&stage, cx));
        after(Duration::from_secs(1), cx);
        let played = played(cx);
        assert!(!played.contains(&"burst"), "{played:?}");
        assert!(played.contains(&"land loud"), "{played:?}");
    }

    /// A board card come merging rings for the press it went with, once, and for no card without one.
    #[test]
    fn rings_a_card_come_merging_once_for_a_press() {
        let app = Box::leak(Box::new(app()));
        let shown = Rc::new(Cell::new(0usize));
        let cards = shown.clone();
        let cx = open(app, move |window, cx| {
            let mut lane = div().flex().flex_col();
            for card in 0..cards.get() {
                let feel =
                    MergeFeel::new(("card", card), Some(MergeFeelStage::Merging)).ring_card(true);
                lane = lane.child(feel.card(div().w(px(200.)).h(px(40.)), window, cx));
            }
            lane.into_any_element()
        });
        let rings =
            |cx: &mut VisualTestContext| played(cx).iter().filter(|play| **play == "ring").count();
        shown.set(1);
        after(Duration::from_millis(16), cx);
        assert_eq!(rings(cx), 0);
        let now = cx.update(|_, cx| crate::motion::now(cx));
        note_press(now);
        shown.set(3);
        after(Duration::from_millis(16), cx);
        assert_eq!(rings(cx), 1);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Landings;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_first_seen_plays_in_full_and_the_rest_quietly_until_a_quiet_spell() {
        let start = Instant::now();
        let mut land = Landings::new();
        let first = land.land(start, true);
        assert!(first.loud);
        assert_eq!(first.delay, Duration::ZERO);
        assert!(!land.land(start + ms(1000), true).loud);
        // Each landing seen keeps the spell going.
        assert!(!land.land(start + ms(3500), true).loud);
        assert!(land.land(start + ms(7000), true).loud);
    }

    #[test]
    fn a_landing_nobody_sees_keeps_the_spell_as_it_was() {
        let start = Instant::now();
        let mut land = Landings::new();
        assert!(!land.land(start, false).loud);
        assert!(land.land(start + ms(500), true).loud);
    }

    #[test]
    fn those_read_at_once_settle_one_after_another() {
        let start = Instant::now();
        let mut land = Landings::new();
        let delays: Vec<Duration> = (0..3).map(|_| land.land(start, true).delay).collect();
        assert_eq!(delays, [ms(0), ms(90), ms(180)]);
        assert_eq!(land.land(start + ms(1000), true).delay, Duration::ZERO);
    }
}
