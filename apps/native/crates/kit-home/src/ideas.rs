//! `home/Ideas`: something to ask, over the home's composer: the end of a sentence that starts "Ask Althar to", from a
//! pool the consumer gives. One is picked as it is first drawn; now and again, while nothing is written and the window
//! is in front, the next comes in. A new pool (a place picked for what is asked) picks again from the same draw.
//! Pressed, it hands the idea to the consumer, which puts it in the composer.
//!
//! The web morphs one idea into the next (the words both share glide to where they stand, the rest dissolve where they
//! stood, its own come in out of a blur, one after another) with Web Animations on each word's measured place; GPUI
//! has no counterpart, so here the next idea replaces the one before at once. And "no field is in use" is not asked:
//! GPUI's window has no `document.activeElement` to ask whether a text field has the focus.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher as _, Hasher as _},
    rc::Rc,
    time::Duration,
};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    primitives::Pressable,
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled,
    Task, Window,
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

/// What the ideas keep across frames: the draw.
struct Kept {
    draw: f64,
}

/// The timer that turns the draw, for as long as the ideas are drawn: hidden, they rest.
#[derive(Default)]
struct Turning {
    /// What the timer was set for: whether it rests, the pool's size and how long each stands.
    timer_for: Option<(usize, u32)>,
    timer: Option<Task<()>>,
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
fn sentence(line: El, lead: &str, idea: &str) -> El {
    let words = lead
        .split(' ')
        .filter(|word| !word.is_empty())
        .map(|word| (word, true))
        .chain(
            idea.split(' ')
                .filter(|word| !word.is_empty())
                .map(|word| (word, false)),
        );
    words.enumerate().fold(line, |line, (at, (word, lead))| {
        let line = if at > 0 { line.text(" ") } else { line };
        line.child(
            el(&STYLES, if lead { "word lead" } else { "word" })
                .tag("span")
                .text(word.to_owned()),
        )
    })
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
        });
        let turns =
            window.use_passing_state((self.id.clone(), "turning"), cx, |_, _| Turning::default());
        // The next, while nothing is written and the window is in front.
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
                            if window.is_window_active() {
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
        let line = match self.on_take {
            None => sentence(el(&STYLES, "line").tag("p"), &lead, &idea),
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
                )
            }
        };
        ideas_el.child(line)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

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

    /// "waits while the window is behind others": the web's also waits while a field is in use, which GPUI can't say.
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
