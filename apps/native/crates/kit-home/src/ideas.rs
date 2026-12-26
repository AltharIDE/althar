//! `home/Ideas`: something to ask, over the home's composer: the end of a sentence that starts "Ask Althar to", from a
//! pool the consumer gives. One is picked as it is first drawn; now and again, while nothing is written, the window is
//! in front and no field of several lines is in use, the next morphs in: the words both share glide to where they stand
//! in it, the rest dissolve where they stood, and its own come in one after another. A new pool (a place picked for
//! what is asked) picks again from the same draw, and morphs. Pressed, it hands the idea to the consumer, which puts it
//! in the composer.
//!
//! With less motion nothing glides or blurs: what goes fades, and what comes fades in.

use std::{
    cell::RefCell,
    collections::{HashMap, hash_map::RandomState},
    hash::{BuildHasher as _, Hasher as _},
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Blurred, Blurring, Blurs, ByScene, Moving},
    motion::{Moved, Timing, mix, now, reduced_motion},
    primitives::Pressable,
};
use althar_tokens::{CubicBezier, EASE_FOLD, Easing};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, LoopPose, Pixels, Point, RenderOnce, SharedString,
    StyleRefinement, Styled, Task, Window, base::input::IndentInline, point, px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("home/Ideas/Ideas.module.css");

/// How long an idea stands before the next comes in, in ms.
pub const IDEAS_EVERY: u32 = 24_000;

/// What a story's JSON gives the ideas beside its handler.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IdeasProps {
    /// The pool: each idea the end of the sentence, starting lower-case ("free up space on this Mac").
    pub ideas: Vec<SharedString>,
    /// Nothing is written: only then does the next come in.
    pub resting: bool,
    /// How long each stands, in ms.
    pub every: u32,
    /// Which idea is first, by its place in the pool; without it, one at random each time it is drawn.
    pub start: Option<usize>,
}

impl Default for IdeasProps {
    fn default() -> IdeasProps {
        IdeasProps {
            ideas: Vec::new(),
            resting: false,
            every: IDEAS_EVERY,
            start: None,
        }
    }
}

/// An idea's draw for its place in a pool of `size`: the middle of its share, so a pool of another size picks near it.
fn draw_of(index: usize, size: usize) -> f64 {
    ((index % size) as f64 + 0.5) / size as f64
}

/// Where a draw falls in a pool of `size`.
fn place_of(draw: f64, size: usize) -> usize {
    (size - 1).min((draw * size as f64).floor() as usize)
}

/// A number from 0 up to, not including, 1, at random; the one `ALTHAR_FAKE_DRAW` says, for a test that holds two
/// windows to the same idea.
fn random() -> f64 {
    #[cfg(feature = "test-hooks")]
    if let Some(draw) = std::env::var("ALTHAR_FAKE_DRAW")
        .ok()
        .and_then(|draw| draw.parse().ok())
    {
        return draw;
    }
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u8(0);
    (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
}

/// Another idea's draw than the one at `draw`, at random: never the same twice in a row.
fn next_after(draw: f64, size: usize) -> f64 {
    let now = place_of(draw, size);
    let other = ((random() * (size - 1) as f64).floor() as usize).min(size.saturating_sub(2));
    draw_of(if other >= now { other + 1 } else { other }, size)
}

/// What the ideas keep across frames: the draw, and where its words stand.
struct Kept {
    draw: f64,
    morph: Rc<RefCell<Morph>>,
}

/// The timer that turns the draw, for as long as the ideas are drawn: hidden, they rest.
#[derive(Default)]
struct Turning {
    /// What the timer was set for: whether it rests, the pool's size and how long each stands.
    timer_for: Option<(usize, u32)>,
    timer: Option<Task<()>>,
}

/// A word's glide to where it stands now: long, settling as a spring does, once what goes has mostly gone.
const GLIDE: Timing = Timing {
    duration: Duration::from_millis(1000),
    easing: EASE_FOLD,
};
const GLIDE_DELAY: Duration = Duration::from_millis(110);

/// Each new word, after the one before it.
const ENTER: Timing = Timing {
    duration: Duration::from_millis(820),
    easing: EASE_FOLD,
};
const ENTER_DELAY: Duration = Duration::from_millis(280);
const ENTER_AFTER: Duration = Duration::from_millis(45);

/// What the next doesn't share, dissolving where it stood.
const LEAVE: Timing = Timing {
    duration: Duration::from_millis(340),
    easing: Easing::CubicBezier(CubicBezier::new(0.4, 0., 0.8, 0.4)),
};

/// How wide the blur is that words come out of and go into, its deviation in px.
const BLUR: f32 = 10.;

/// The line's font size, which its words' moves are shares of.
const EM: f32 = 30.;

/// A word of the sentence: of its start, which every idea shares, or the idea's; the word; and how often it came before.
/// One two ideas share is the same in both, and glides.
type Key = (bool, SharedString, usize);

/// The sentence's words, each by its key.
fn words_of(lead: &str, idea: &str) -> Vec<Key> {
    let mut seen: HashMap<(bool, &str), usize> = HashMap::new();
    let split = |words, lead| str::split(words, ' ').map(move |word| (lead, word));
    let words = split(lead, true).chain(split(idea, false));
    let words = words.filter(|(_, word)| !word.is_empty());
    words
        .map(|(lead, word)| {
            let before = seen.entry((lead, word)).or_default();
            *before += 1;
            (lead, word.to_owned().into(), *before - 1)
        })
        .collect()
}

/// A word the next idea doesn't share, where it stood.
#[derive(Clone)]
struct Gone {
    word: Key,
    at: Point<Pixels>,
    since: Instant,
}

/// Where the words stand, and how those of the last idea become this one's.
#[derive(Default)]
struct Morph {
    /// The sentence drawn last.
    words: Vec<Key>,
    /// Where each word was laid out last, not as it was drawn on its way.
    laid: HashMap<Key, Point<Pixels>>,
    /// When this idea came in, where one was before.
    since: Option<Instant>,
    /// Where each word it shares stood, until it is laid out; then how far it comes from.
    from: HashMap<Key, Point<Pixels>>,
    by: HashMap<Key, Point<Pixels>>,
    /// The place in the line of those coming in, of its own words.
    entering: HashMap<Key, u32>,
    gone: Vec<Gone>,
    /// Draws it again as the last word stands, where the scene moves them.
    ends: Option<Task<()>>,
    /// The words as they are blurred, while any is on its way.
    blurs: Blurs,
}

impl Morph {
    /// The words as they are to be drawn at `now`, a change of them begun.
    fn turn(&mut self, words: Vec<Key>, now: Instant) {
        self.gone
            .retain(|gone| !LEAVE.done(now.saturating_duration_since(gone.since)));
        if self.words == words {
            return;
        }
        let stood = std::mem::take(&mut self.laid);
        let first = self.words.is_empty();
        self.words = words;
        if first {
            return;
        }
        self.since = Some(now);
        self.ends = None;
        self.by.clear();
        self.entering.clear();
        self.from.clear();
        for (word, at) in stood {
            if self.words.contains(&word) {
                self.from.insert(word, at);
            } else {
                let since = now;
                self.gone.push(Gone { word, at, since });
            }
        }
        for word in &self.words {
            if !self.from.contains_key(word) {
                let place = self.entering.len() as u32;
                self.entering.insert(word.clone(), place);
            }
        }
    }

    /// How long ago this idea came in, while any of its words is still on its way.
    fn going(&mut self, now: Instant) -> Option<Duration> {
        let elapsed = now.saturating_duration_since(self.since?);
        if elapsed >= self.whole() {
            self.since = None;
            self.blurs.clear();
            return None;
        }
        Some(elapsed)
    }

    /// How long it takes for all of them to stand.
    fn whole(&self) -> Duration {
        let last = ENTER_AFTER * (self.entering.len() as u32).saturating_sub(1);
        (GLIDE_DELAY + GLIDE.duration).max(ENTER_DELAY + last + ENTER.duration)
    }
}

/// How the words are moved as one idea becomes the next.
#[derive(Clone, Copy)]
enum Mover<'a> {
    /// By the view, drawn anew for each frame: the first, which finds where they stand, and where the scene can't.
    View,
    /// By the scene, drawn once.
    Scene {
        by: &'a ByScene,
        since: Instant,
        whole: Duration,
        window: &'a Window,
    },
}

/// How a word is drawn a moment into the morph.
#[derive(Clone, Copy)]
struct Look {
    opacity: f32,
    /// How far down it is drawn, in px.
    down: f32,
    scale: f32,
    /// How much of the way from where it stood is left.
    left: f32,
    /// How wide its blur is, its deviation in px; none for a word that is never through one.
    blur: Option<f32>,
}

impl Look {
    const REST: Look = Look {
        opacity: 1.,
        down: 0.,
        scale: 1.,
        left: 0.,
        blur: None,
    };

    /// Coming in, `progress` of the way; only faded with less motion.
    fn entering(progress: f32, still: bool) -> Look {
        match still {
            true => Look {
                opacity: progress,
                ..Look::REST
            },
            false => Look {
                opacity: progress,
                down: mix(0.2 * EM, 0., progress),
                scale: mix(0.94, 1., progress),
                left: 0.,
                blur: Some(mix(BLUR, 0., progress)),
            },
        }
    }

    /// Dissolving where it stood.
    fn leaving(progress: f32, still: bool) -> Look {
        match still {
            true => Look {
                opacity: 1. - progress,
                left: 1.,
                ..Look::REST
            },
            false => Look {
                opacity: 1. - progress,
                down: mix(0., -0.16 * EM, progress),
                scale: mix(1., 0.96, progress),
                left: 1.,
                blur: Some(mix(0., BLUR, progress)),
            },
        }
    }

    /// How the scene has it, `by` from where it is laid out to where it stood.
    fn pose(self, by: Point<Pixels>) -> LoopPose {
        LoopPose {
            shift: point(
                f32::from(by.x) * self.left,
                f32::from(by.y) * self.left + self.down,
            ),
            scale: point(self.scale, self.scale),
            opacity: self.opacity.max(0.),
            ..LoopPose::default()
        }
    }

    /// `word` drawn so, moved from where it is laid out by what `from` says of there.
    /// `moving` has the scene move it from there.
    fn draw(
        self,
        word: El,
        moving: Option<Moves>,
        blurs: Blurs,
        from: impl FnOnce(Point<Pixels>) -> Point<Pixels> + 'static,
    ) -> El {
        let word = match self.opacity {
            opacity if opacity < 1. && self.blur.is_none() => {
                let faded = StyleRefinement::default().opacity(opacity.max(0.));
                word.refine(&faded)
            }
            _ => word,
        };
        word.around(move |word| {
            let word = match (moving, self.blur) {
                (Some(Moves::Glides(moving)), _) => moving.draw(word).into_any_element(),
                (Some(Moves::Blurs(moving)), _) => moving.draw(word, &blurs).into_any_element(),
                (None, Some(blur)) => {
                    Blurred::held(word, blur, self.opacity, &blurs).into_any_element()
                }
                (None, None) => word,
            };
            Moved::new(word, point(px(0.), px(0.)), self.scale)
                .placed(move |laid| {
                    let from = from(laid.origin);
                    point(from.x * self.left, from.y * self.left + px(self.down))
                })
                .into_any_element()
        })
    }
}

/// How the scene moves a word: where it glides or fades, or through a blur too.
enum Moves {
    Glides(Moving),
    Blurs(Blurring),
}

impl Mover<'_> {
    /// What has the scene move a word as `look` says of it so long into the morph, `by` from where it is laid out to where
    /// it stood; none where the view does.
    fn moving(
        self,
        look: impl Fn(Duration) -> Look + 'static,
        from: Point<Pixels>,
    ) -> Option<Moves> {
        match self {
            Mover::View => None,
            Mover::Scene {
                by,
                since,
                whole,
                window,
            } => {
                let blurs = look(Duration::ZERO).blur.is_some();
                let at = move |share: f32| look(whole.mul_f32(share));
                Some(match blurs {
                    true => {
                        let pose =
                            move |share| (at(share).pose(from), at(share).blur.unwrap_or(0.));
                        Moves::Blurs(Blurring::once(by, since, whole, pose, window))
                    }
                    false => {
                        let pose = move |share| at(share).pose(from);
                        Moves::Glides(Moving::once(by, since, whole, pose, window))
                    }
                })
            }
        }
    }
}

/// What opens the sentence's idea: its words.
pub type Take = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// Something to ask, over the composer.
#[derive(IntoElement)]
pub struct Ideas {
    id: ElementId,
    props: IdeasProps,
    on_take: Option<Take>,
    lead: Option<SharedString>,
    style: StyleRefinement,
}

impl Ideas {
    pub fn new(id: impl Into<ElementId>, props: IdeasProps) -> Ideas {
        Ideas {
            id: id.into(),
            props,
            on_take: None,
            lead: None,
            style: StyleRefinement::default(),
        }
    }

    /// The sentence pressed, with its idea. Without it, it is only read.
    pub fn on_take(
        mut self,
        take: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Ideas {
        self.on_take = Some(Rc::new(take));
        self
    }

    /// The window's own words for the sentence's start (`text.lead`).
    pub fn lead(mut self, lead: impl Into<SharedString>) -> Ideas {
        self.lead = Some(lead.into());
        self
    }
}

impl Styled for Ideas {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// `line` holding the sentence's words: the start every idea shares, quieter, then the idea's, each a box of its own
/// with a space before it. The web wraps a word and its space in a span of no class; here they stand in the line
/// itself, since a span holding an inline box is not set in its block's lines.
#[allow(clippy::too_many_arguments)]
fn sentence(
    line: El,
    lead: &str,
    idea: &str,
    kept: &Rc<RefCell<Morph>>,
    now: Instant,
    still: bool,
    by: Option<&ByScene>,
    window: &Window,
) -> El {
    let words = words_of(lead, idea);
    let (elapsed, gone, mover) = {
        let mut morph = kept.borrow_mut();
        morph.turn(words.clone(), now);
        let elapsed = morph.going(now);
        // Once each was laid out, how far it comes from is known.
        let mover = match (by, morph.since) {
            (Some(by), Some(since)) if morph.from.is_empty() && since < now => Mover::Scene {
                by,
                since,
                whole: morph.whole(),
                window,
            },
            _ => Mover::View,
        };
        (elapsed, morph.gone.clone(), mover)
    };
    let said = |class, word: &Key| el(&STYLES, class).tag("span").text(word.1.clone());
    let line = words.into_iter().enumerate().fold(line, |line, (at, key)| {
        let line = if at > 0 { line.text(" ") } else { line };
        let entering = kept.borrow().entering.get(&key).copied();
        let look = move |elapsed: Duration| match entering {
            Some(place) => {
                let delay = ENTER_DELAY + ENTER_AFTER * place;
                Look::entering(ENTER.after(delay, elapsed), still)
            }
            None => Look {
                left: match still {
                    true => 0.,
                    false => 1. - GLIDE.after(GLIDE_DELAY, elapsed),
                },
                ..Look::REST
            },
        };
        let word = said(if key.0 { "word lead" } else { "word" }, &key);
        let (look, moving) = match (elapsed, mover) {
            (None, _) => (Look::REST, None),
            (Some(elapsed), Mover::View) => (look(elapsed), None),
            (Some(_), Mover::Scene { .. }) => {
                let from = kept.borrow().by.get(&key).copied().unwrap_or_default();
                (Look::REST, mover.moving(look, from))
            }
        };
        let kept = kept.clone();
        let blurs = kept.borrow().blurs.clone();
        line.child(look.draw(word, moving, blurs, move |laid| {
            let mut morph = kept.borrow_mut();
            morph.laid.insert(key.clone(), laid);
            if let Some(stood) = morph.from.remove(&key) {
                morph.by.insert(key.clone(), stood - laid);
            }
            morph.by.get(&key).copied().unwrap_or_default()
        }))
    });
    if gone.is_empty() {
        return line;
    }
    let ghosts = gone.into_iter().map(|gone| {
        let look = move |elapsed| Look::leaving(LEAVE.progress(elapsed), still);
        let word = said(if gone.word.0 { "ghost lead" } else { "ghost" }, &gone.word)
            .style("left", "0px")
            .style("top", "0px");
        let (look, moving) = match mover {
            Mover::View => (look(now.saturating_duration_since(gone.since)), None),
            // Drawn where it stood, where the scene has it go.
            Mover::Scene { .. } => {
                let stands = Look {
                    left: 1.,
                    ..Look::REST
                };
                (stands, mover.moving(look, Point::default()))
            }
        };
        let blurs = kept.borrow().blurs.clone();
        look.draw(word, moving, blurs, move |laid| gone.at - laid)
    });
    line.child(
        el(&STYLES, "gone")
            .tag("span")
            .attr("aria-hidden", "true")
            .children(ghosts),
    )
}

impl RenderOnce for Ideas {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.home.ideas;
        let lead: SharedString = self.lead.unwrap_or(text.lead.into());
        let IdeasProps {
            ideas,
            resting,
            every,
            start,
        } = self.props;
        let size = ideas.len();
        let kept = window.use_keyed_state((self.id.clone(), "ideas"), cx, |_, _| Kept {
            draw: match start {
                Some(start) if size > 0 => draw_of(start, size),
                _ => random(),
            },
            morph: Rc::default(),
        });
        let turns =
            window.use_passing_state((self.id.clone(), "turning"), cx, |_, _| Turning::default());
        // The next, while nothing is written, the window is in front and no field of several lines is in use.
        let turning = (resting && size >= 2).then_some((size, every));
        if turns.read(cx).timer_for != turning {
            let timer = turning.map(|(size, every)| {
                let kept = kept.clone();
                window.spawn(cx, async move |cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(every as u64))
                            .await;
                        let turned = cx.update(|window, cx| {
                            // Only a field of several lines hears what indents one.
                            let writing = window.is_action_available(&IndentInline, cx);
                            if window.is_window_active() && !writing {
                                kept.update(cx, |kept, _| kept.draw = next_after(kept.draw, size));
                                window.refresh();
                            }
                        });
                        if turned.is_err() {
                            break;
                        }
                    }
                })
            });
            turns.update(cx, |turns, _| {
                turns.timer_for = turning;
                turns.timer = timer;
            });
        }
        let ideas_el = el(&STYLES, "ideas").refine(&self.style);
        if size == 0 {
            return ideas_el.children(None);
        }
        let idea = ideas[place_of(kept.read(cx).draw, size)].clone();
        let (morph, now, still) = (kept.read(cx).morph.clone(), now(cx), reduced_motion(cx));
        let by = ByScene::of((self.id.clone(), "morph"), window, cx);
        let line = match self.on_take {
            None => sentence(
                el(&STYLES, "line").tag("p"),
                &lead,
                &idea,
                &morph,
                now,
                still,
                by.as_ref(),
                window,
            ),
            Some(take) => {
                let (name, said) = (text.whole(&lead, &idea), idea.clone());
                let (root, pointer) = Pressable {
                    on_click: Some(Rc::new(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            take(&said, window, cx)
                        },
                    )),
                    ..Pressable::new(
                        (self.id.clone(), "take").into(),
                        name.into(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                // The sentence whole: its words are drawn apart.
                sentence(
                    el(&STYLES, "line pressable")
                        .tag("button")
                        .attr("type", "button")
                        .pointer(pointer)
                        .on(root)
                        .observed(),
                    &lead,
                    &idea,
                    &morph,
                    now,
                    still,
                    by.as_ref(),
                    window,
                )
            }
        };
        let mut morph = morph.borrow_mut();
        let going = morph.going(now);
        if going.is_some() || !morph.gone.is_empty() {
            match going {
                // Drawn once more as they stand; each is moved there by the scene meanwhile.
                Some(elapsed) if by.is_some() && morph.since != Some(now) => {
                    if morph.ends.is_none() {
                        let (kept, left) = (kept.downgrade(), morph.whole() - elapsed);
                        morph.ends = Some(cx.spawn(async move |cx| {
                            cx.background_executor().timer(left).await;
                            let _ = kept.update(cx, |_, cx| cx.notify());
                        }));
                    }
                }
                _ => window.request_animation_frame(),
            }
        }
        ideas_el.child(line)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::{
        IntoElement, ParentElement as _, Role, Styled as _, VisualTestContext, div, px,
    };

    use super::{IDEAS_EVERY, Ideas, IdeasProps};
    use crate::harness::{after, app, click, frame, nodes};

    /// A window in front, showing what `draw` makes.
    fn open(
        app: &mut gpui_kit::TestAppContext,
        draw: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement + 'static,
    ) -> &mut VisualTestContext {
        let cx = crate::harness::open(app, draw);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        frame(cx);
        cx
    }

    const POOL: [&str; 4] = [
        "free up space on this Mac",
        "find what’s holding port 6196",
        "work out why this Mac is slow",
        "tidy my desktop",
    ];

    fn props(ideas: &[&str], start: Option<usize>, every: u32, resting: bool) -> IdeasProps {
        IdeasProps {
            ideas: ideas.iter().map(|idea| (*idea).into()).collect(),
            resting,
            every,
            start,
        }
    }

    /// The sentence the line says now: its button's name.
    fn said(cx: &mut VisualTestContext) -> Option<String> {
        nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button)
            .and_then(|node| node.node.label().map(str::to_owned))
    }

    /// The lines of text the window paints, joined.
    fn read(cx: &mut VisualTestContext) -> String {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    #[test]
    fn starts_at_the_idea_it_is_told_and_hands_it_over_when_pressed() {
        let taken: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let log = taken.clone();
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            Ideas::new("ideas", props(&POOL, Some(2), IDEAS_EVERY, true))
                .on_take(move |idea, _, _| log.borrow_mut().push(idea.to_string()))
                .into_any_element()
        });
        assert_eq!(
            said(cx).as_deref(),
            Some("Ask Althar to work out why this Mac is slow")
        );
        let at = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button)
            .unwrap()
            .bounds
            .center();
        click(at, cx);
        assert_eq!(*taken.borrow(), ["work out why this Mac is slow"]);
    }

    #[test]
    fn is_only_read_with_nothing_to_take_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Ideas::new("ideas", props(&POOL, Some(0), IDEAS_EVERY, true)).into_any_element()
        });
        assert_eq!(said(cx), None);
        assert_eq!(read(cx), "Ask Althar to free up space on this Mac");
    }

    #[test]
    fn starts_its_sentence_in_the_windows_own_words() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Ideas::new("ideas", props(&POOL, Some(0), IDEAS_EVERY, true))
                .on_take(|_, _, _| {})
                .lead("Try asking to")
                .into_any_element()
        });
        assert_eq!(
            said(cx).as_deref(),
            Some("Try asking to free up space on this Mac")
        );
    }

    #[test]
    fn picks_one_of_the_pool_at_random_without_a_start() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Ideas::new("ideas", props(&POOL, None, IDEAS_EVERY, true))
                .on_take(|_, _, _| {})
                .into_any_element()
        });
        let said = said(cx).unwrap();
        assert!(
            POOL.iter()
                .any(|idea| said == format!("Ask Althar to {idea}"))
        );
    }

    #[test]
    fn swaps_only_while_nothing_is_written() {
        let resting = Rc::new(Cell::new(false));
        let mut app = app();
        let flag = resting.clone();
        let cx = open(&mut app, move |_, _| {
            Ideas::new("ideas", props(&POOL, Some(0), 1000, flag.get()))
                .on_take(|_, _, _| {})
                .into_any_element()
        });
        let first = said(cx);
        after(Duration::from_secs(5), cx);
        assert_eq!(said(cx), first);
        resting.set(true);
        frame(cx);
        after(Duration::from_millis(1000), cx);
        assert_ne!(said(cx), first);
    }

    #[test]
    fn waits_while_the_window_is_behind_others() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Ideas::new("ideas", props(&POOL, Some(0), 1000, true))
                .on_take(|_, _, _| {})
                .into_any_element()
        });
        let first = said(cx);
        cx.deactivate_window();
        after(Duration::from_secs(3), cx);
        assert_eq!(said(cx), first);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        after(Duration::from_millis(1000), cx);
        assert_ne!(said(cx), first);
    }

    /// Where each word is painted from the left, in the window's px.
    fn places(cx: &mut VisualTestContext) -> Vec<(String, f32)> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            let lines = althar_kit::observe::painted_text(window).into_iter();
            let word =
                |line: gpui_kit::PaintedText| (line.text.to_string(), line.bounds.left().into());
            lines.map(word).collect()
        })
    }

    /// The words both ideas share glide from where they stood; the rest dissolve there, and are gone by the end. Drawn anew
    /// for each frame, for its lines to be read where they show: `tests/ideas_same.rs` holds the scene to the same.
    #[test]
    fn morphs_one_idea_into_the_next() {
        althar_kit::foundations::loops::sample(true);
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let pool = ["tidy my desktop", "make room on my desktop"];
            let ideas =
                Ideas::new("ideas", props(&pool, Some(0), 5000, true)).on_take(|_, _, _| {});
            div().w(px(640.)).child(ideas).into_any_element()
        });
        let of = |places: &[(String, f32)], word: &str| {
            places
                .iter()
                .find(|(said, _)| said == word)
                .map(|(_, x)| *x)
        };
        let before = places(cx);
        after(Duration::from_millis(5000), cx);
        let began = places(cx);
        for word in ["Ask", "my", "tidy", "desktop"] {
            let (was, is) = (of(&before, word).unwrap(), of(&began, word).unwrap());
            assert!((was - is).abs() < 1., "{word} began at {is}, not {was}");
        }
        after(Duration::from_millis(500), cx);
        let halfway = places(cx);
        after(Duration::from_millis(2000), cx);
        let done = places(cx);
        assert_eq!(of(&halfway, "tidy"), None);
        assert_eq!(of(&done, "tidy"), None);
        assert!(of(&done, "room").is_some());
        let [from, between, to] =
            [&began, &halfway, &done].map(|places| of(places, "Ask").unwrap());
        assert!(to - from > 20., "the line is laid out anew: {from} to {to}");
        assert!(
            from < between && between < to,
            "{from} to {to}, by {between}"
        );
    }

    /// While the person is in a field of several lines, as the composer, the idea stays.
    #[test]
    fn waits_while_a_field_is_in_use() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let ideas =
                Ideas::new("ideas", props(&POOL, Some(0), 1000, true)).on_take(|_, _, _| {});
            let field = althar_kit::primitives::Field::area("ask");
            div().child(ideas).child(field).into_any_element()
        });
        let first = said(cx);
        let field = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::MultilineTextInput)
            .unwrap()
            .bounds
            .center();
        click(field, cx);
        after(Duration::from_secs(3), cx);
        assert_eq!(said(cx), first);
        cx.update(|window, cx| window.blur(cx));
        frame(cx);
        after(Duration::from_millis(1000), cx);
        assert_ne!(said(cx), first);
    }

    #[test]
    fn stands_for_its_own_time_by_default() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Ideas::new("ideas", props(&POOL, Some(0), IDEAS_EVERY, true))
                .on_take(|_, _, _| {})
                .into_any_element()
        });
        let first = said(cx);
        after(Duration::from_millis(IDEAS_EVERY as u64 - 1), cx);
        assert_eq!(said(cx), first);
        after(Duration::from_millis(1), cx);
        assert_ne!(said(cx), first);
    }

    #[test]
    fn never_shows_the_same_idea_twice_in_a_row() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Ideas::new("ideas", props(&POOL, Some(0), 1000, true))
                .on_take(|_, _, _| {})
                .into_any_element()
        });
        let mut seen = vec![said(cx)];
        for _ in 0..20 {
            after(Duration::from_millis(1000), cx);
            seen.push(said(cx));
        }
        assert!(seen.windows(2).all(|pair| pair[0] != pair[1]));
        let distinct: std::collections::HashSet<_> = seen.iter().collect();
        assert!(distinct.len() > 2);
    }

    #[test]
    fn picks_again_from_the_same_draw_when_the_pool_changes() {
        let project = Rc::new(Cell::new(false));
        let mut app = app();
        let flag = project.clone();
        let cx = open(&mut app, move |_, _| {
            let pool: &[&str] = if flag.get() {
                &["a", "b", "c", "d", "e", "f", "g", "h"]
            } else {
                &POOL
            };
            Ideas::new("ideas", props(pool, Some(1), IDEAS_EVERY, true))
                .on_take(|_, _, _| {})
                .into_any_element()
        });
        assert_eq!(
            said(cx).as_deref(),
            Some("Ask Althar to find what’s holding port 6196")
        );
        // The second of four is three-eighths of the way along: the fourth of eight.
        project.set(true);
        frame(cx);
        assert_eq!(said(cx).as_deref(), Some("Ask Althar to d"));
    }

    #[test]
    fn stays_with_a_pool_of_one_and_draws_nothing_with_none() {
        let pool = Rc::new(RefCell::new(vec!["tidy my desktop"]));
        let mut app = app();
        let ideas = pool.clone();
        let cx = open(&mut app, move |_, _| {
            Ideas::new("ideas", props(&ideas.borrow(), None, 1000, true))
                .on_take(|_, _, _| {})
                .into_any_element()
        });
        after(Duration::from_secs(5), cx);
        assert_eq!(said(cx).as_deref(), Some("Ask Althar to tidy my desktop"));
        pool.borrow_mut().clear();
        frame(cx);
        assert_eq!(said(cx), None);
    }
}
