//! `thread/WorkedFor`: a turn's work. While the turn runs: one quiet header, how long it has worked, a hairline under
//! it; under that, what the agent has said on the way, in its own words, and one quiet line for what it is doing
//! now, replaced in place as it moves on, never a list. Once it answers, or ends, all of it folds away under the
//! header, which says how long it worked and opens to every step, thought and word of it.
//!
//! The header's chevron turns a quarter as it opens, over `--fold`, on the web; the engine draws no turn, so here it
//! is the icon's own picture, pointing along or down.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{self, El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName, Turning},
    observe::{Observe as _, ObservePart as _},
    primitives::{Disclosure, DisclosureTrigger, Fold, OpenWith, Pressable, Unfold},
};
use althar_kit_reads::markdown::column;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, Window, div, prelude::FluentBuilder as _,
};

use crate::part::{Held, IntoEl, has_opened, holding, lazy};

static STYLES: Module = Module::new("thread/WorkedFor/WorkedFor.module.css");

type DrawSaid = Rc<dyn Fn(&SharedString, &SharedString) -> AnyElement>;

/// What it has said on the way, and how one is drawn.
struct OnTheWay {
    said: Rc<[(SharedString, SharedString)]>,
    draw: DrawSaid,
}

impl OnTheWay {
    /// `el`, a column, holding them.
    fn into(self, el: El, id: ElementId, window: &mut Window, cx: &mut App) -> El {
        let OnTheWay { said, draw } = self;
        let words = said.clone();
        column(
            id,
            el,
            said.len(),
            // By how many lines its words may take.
            move |at| (words[at].1.len() / 95 + 1) as f32 * 13. * 1.6,
            move |at| {
                let (one, words) = said[at].clone();
                let draw = draw.clone();
                let kept_as = SharedString::from(format!("way-{one}"));
                css::kept(kept_as, words.clone(), move |_, _| draw(&one, &words))
                    // Put where it comes to be as the turn is drawn again about it, which each step has it.
                    .travels(true)
                    .into_any_element()
            },
            window,
            cx,
        )
    }
}

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A turn's work, under one header.
#[derive(IntoElement)]
pub struct WorkedFor {
    id: ElementId,
    took: SharedString,
    most: Option<SharedString>,
    spent: Vec<SharedString>,
    live: bool,
    said: Vec<Held>,
    way: Option<OnTheWay>,
    now: Vec<Held>,
    children: Option<Vec<Held>>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl WorkedFor {
    /// A turn's work, and how long it took, or has taken so far.
    pub fn new(id: impl Into<ElementId>, took: impl Into<SharedString>) -> WorkedFor {
        WorkedFor {
            id: id.into(),
            took: took.into(),
            most: None,
            spent: Vec::new(),
            live: false,
            said: Vec::new(),
            way: None,
            now: Vec::new(),
            children: None,
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    /// Once it is over, the part of its time that took most, where one did.
    pub fn most(mut self, most: impl Into<SharedString>) -> WorkedFor {
        self.most = Some(most.into());
        self
    }

    /// Once it is over, where all its time went, a few words each, what opening it shows first.
    pub fn spent(mut self, spent: Vec<SharedString>) -> WorkedFor {
        self.spent = spent;
        self
    }

    /// The turn is at work: its header counts, and under it stand what it has said on the way and what it is doing.
    pub fn live(mut self, live: bool) -> WorkedFor {
        self.live = live;
        self
    }

    /// While it works: what it has said on the way, in order.
    pub fn said(mut self, said: impl IntoIterator<Item = Held>) -> WorkedFor {
        self.said.extend(said);
        self
    }

    /// The same, each by its id and its words, which `draw` makes one of: drawn once, and again only as its words are others, and
    /// those far from what shows aren't. What an agent said for two hours is else drawn again for each word it goes on to say.
    pub fn on_the_way(
        mut self,
        said: Vec<(SharedString, SharedString)>,
        draw: impl Fn(&SharedString, &SharedString) -> AnyElement + 'static,
    ) -> WorkedFor {
        self.way = (!said.is_empty()).then(|| OnTheWay {
            said: said.into(),
            draw: Rc::new(draw),
        });
        self
    }

    /// While it works: what it is doing now, one line that changes in place ([`WorkNow`]).
    pub fn now(mut self, now: impl IntoIterator<Item = Held>) -> WorkedFor {
        self.now.extend(now);
        self
    }

    /// Everything it did, in order: what the header opens to. Without it, the header doesn't open.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> WorkedFor {
        self.children.get_or_insert_default().extend(held);
        self
    }

    /// It opens, if `opens`, to steps that [`has_opened`] said needn't be made yet.
    pub fn opens(mut self, opens: bool) -> WorkedFor {
        if opens {
            self.children.get_or_insert_default();
        }
        self
    }

    pub fn open(mut self, open: bool) -> WorkedFor {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> WorkedFor {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> WorkedFor {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for WorkedFor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// What a turn's work keeps: open, where nothing outside says, and whether it was at work as last drawn.
struct Kept {
    opened: bool,
    was_live: bool,
}

impl IntoEl for WorkedFor {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.worked_for;
        let id = self.id.clone();
        let (live, default_open) = (self.live, self.default_open);
        let kept = window.use_keyed_state((id.clone(), "worked-for"), cx, move |_, _| Kept {
            opened: default_open,
            was_live: live,
        });
        // Its work folds as it ends, opened to watch it or not; once over, it opens again on a click.
        let ended = kept.read(cx).was_live && !live;
        let mut opened = self.open.unwrap_or(kept.read(cx).opened);
        if ended && opened {
            opened = false;
            if let Some(on) = &self.on_open_change {
                on(false, window, cx);
            }
        }
        if ended || kept.read(cx).was_live != live {
            kept.update(cx, |kept, _| {
                kept.was_live = live;
                if ended {
                    kept.opened = false;
                }
            });
        }

        let spent = (!live && !self.spent.is_empty()).then_some(self.spent);
        let opens = self.children.is_some() || spent.is_some();
        let took: SharedString = if live {
            t.working(&self.took).into()
        } else {
            t.took(&self.took).into()
        };
        let most = self.most.filter(|_| !live);
        let name: SharedString = match &most {
            Some(most) => format!("{took} · {most}").into(),
            None => took.clone(),
        };
        let turn = ElementId::from((id.clone(), "turn"));
        let head = move |head: El| {
            let mut head = head.child(el(&STYLES, "took").tag("span").text(took));
            if let Some(most) = most {
                head = head.child(el(&STYLES, "most").tag("span").text(format!("· {most}")));
            }
            if opens {
                head = head.child(
                    el(&STYLES, "chevron")
                        .tag("svg")
                        .styling(Turning::on(turn.clone(), 10.).turned(opened)),
                );
            }
            head
        };
        let showing = !self.said.is_empty() || self.way.is_some() || !self.now.is_empty();
        // Opened, every step shows, these among them; so they fold away while it is. Away, as over, none is made.
        let way = id.clone();
        let (said, words, now) = (self.said, self.way, self.now);
        let going = Unfold::new((id.clone(), "going"), live && showing && !opened).made(
            move |window, cx| {
                let mut doing = el(&STYLES, "live");
                if let Some(words) = words {
                    doing = words.into(doing, (way, "way").into(), window, cx);
                }
                holding(holding(doing, said), now).into_any_element()
            },
        );
        let worked = el(&STYLES, "worked")
            .attr("data-rhythm", Rhythm::Fold.name())
            .attr("data-state", if opened { "open" } else { "closed" })
            .when(live, |worked| worked.attr("data-live", "true"));
        if !opens {
            return worked
                .child(
                    head(el(&STYLES, "head"))
                        .on(div().id((id.clone(), "head")))
                        .finish(move |head| {
                            head.aria(Aria {
                                busy: live,
                                ..Aria::default()
                            })
                            .into_any_element()
                        }),
                )
                .element(going);
        }
        let head_id: ElementId = (id.clone(), "head").into();
        let mut trail = el(&STYLES, "trail");
        if let Some(spent) = spent {
            trail = trail.child(el(&STYLES, "spent").tag("p").text(spent.join(" · ")));
        }
        trail = holding(trail, self.children.unwrap_or_default());
        let (controlled, on) = (self.open, self.on_open_change);
        let yet = has_opened(&id, window, cx);
        worked
            .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                (
                    lazy(move |window, cx| {
                        let forced = forced::take(Kind::new("button"));
                        let mut pressable = Pressable::new(head_id.clone(), name, forced);
                        pressable.focus = Some(opening.focus);
                        pressable.expanded = opening.expanded;
                        let (root, pointer) = pressable.build(window, cx);
                        head(el(&STYLES, "head").tag("button"))
                            .id(head_id)
                            .pointer(pointer)
                            .on(root)
                            // The web's says it on the button too, which no screen reader gets as a state of one: an
                            // attribute here, and a state where the row is no button.
                            .when(live, |row| row.attr("aria-busy", "true"))
                            .finish(|head| head.observe().into_any_element())
                    })
                    .into_any_element(),
                    true,
                )
            }))))
            .element(Fold::new().bleed(false).child(trail))
            .element(going)
            .on(div().id((id.clone(), "worked")))
            .finish(move |host| {
                Disclosure::new(id)
                    .open(opened)
                    .on_open_change(move |next, window, cx| {
                        if controlled.is_none() {
                            kept.update(cx, |kept, _| kept.opened = next);
                        }
                        yet.update(cx, |yet, _| *yet |= next);
                        if let Some(on) = &on {
                            on(next, window, cx);
                        }
                    })
                    .child(host)
                    .into_any_element()
            })
    }
}

/// What goes on now, its words shimmering: a light passes over them while it does. It comes in by a fade.
pub fn shimmer(words: impl Into<SharedString>) -> El {
    let words: SharedString = words.into();
    el(&STYLES, "doing")
        .tag("span")
        // Named, as the web's capture names what fades in.
        .id("doing")
        .on(div().id("doing"))
        .finish(|doing| doing.part("doing").into_any_element())
        .text(words.clone())
        // The light passing over them: their copy, drawn by its style, never read, found or copied twice.
        .child(
            el(&STYLES, "sheen")
                .tag("span")
                .attr("data-words", words)
                .attr("aria-hidden", "true"),
        )
}

/// What a turn is doing now, under what it has said: one quiet line, its words shimmering, replaced in place by the
/// next step, never kept. `icon` is what kind of step it is, as its row in the work shows it; none for thinking.
pub fn work_now(icon: Option<IconName>, words: impl Into<SharedString>) -> El {
    let words: SharedString = words.into();
    let mut now = el(&STYLES, "now").tag("p").attr("title", words.clone());
    if let Some(icon) = icon {
        now = now.child(
            el(&STYLES, "icon")
                .tag("svg")
                .styling(Icon::new(icon).size(12.)),
        );
    }
    now.child(shimmer(words))
}

#[cfg(test)]
mod part_tests {
    use std::time::Duration;

    use gpui_kit::IntoElement as _;

    use super::shimmer;
    use crate::flow_test::{after, app, open};

    /// What it is doing now comes in by a fade, and is named for the motion capture as the web names it.
    #[test]
    fn what_it_is_doing_now_fades_in_by_name() {
        let mut app = app();
        let cx = open(&mut app, |_, _| shimmer("Thinking").into_any_element());
        let doing = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| althar_kit::observe::parts(window))
                .into_iter()
                .find(|part| part.name == "doing")
        };
        let first = doing(cx).expect("the part, named");
        assert!(first.opacity < 1., "it starts faint: {}", first.opacity);
        after(Duration::from_millis(600), cx);
        assert_eq!(doing(cx).expect("the part").opacity, 1.);
    }

    /// However long it has worked, one more word of what it says now has that drawn again and nothing it said before, and what
    /// stands on the page for it is no more than for a turn just begun.
    #[test]
    fn one_more_word_costs_a_turn_hours_long_what_it_costs_a_short_one() {
        use althar_kit::css;
        use althar_kit_reads::markdown::Markdown;
        use gpui_kit::{
            AppContext as _, InteractiveElement as _, ParentElement as _, SharedString,
            StatefulInteractiveElement as _, Styled as _, div, px,
        };

        use crate::{flow_test::frame, part::IntoEl as _};

        let costs = |said: usize, still: bool| {
            let mut app = app();
            app.update(|cx| cx.set_reduce_motion(still));
            let scroll = gpui_kit::ScrollHandle::new();
            let now = app.update(|cx| cx.new(|_| String::from("It reads the limit")));
            let cx = open(&mut app, {
                let (scroll, now) = (scroll.clone(), now.clone());
                move |window, cx| {
                    let way = (0..said)
                        .map(|at| {
                            let words = format!(
                                "Round {at}: the limiter **wraps** it.\n\n- One\n- Two\n\n```ts\nlet a = {at}\n```\n"
                            );
                            (SharedString::from(format!("m{at}")), words.into())
                        })
                        .collect();
                    let worked = super::WorkedFor::new("worked", "4m")
                        .live(true)
                        .on_the_way(way, |id, words| {
                            let id = SharedString::from(format!("way:{id}"));
                            Markdown::new(id, words.clone()).into_any_element()
                        })
                        .into_el(window, cx);
                    let words = SharedString::from(now.read(cx).clone());
                    div()
                        .id("thread")
                        .w(px(600.))
                        .h(px(500.))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .child(worked)
                        .child(css::kept("words", words.clone(), move |_, _| {
                            Markdown::new("now", words.clone()).streaming(true)
                        }))
                        .into_any_element()
                }
            });
            (0..said / 8 + 20).for_each(|_| frame(cx));
            scroll.scroll_to_bottom();
            (0..20).for_each(|_| frame(cx));
            let drawn = |cx: &mut gpui_kit::VisualTestContext| {
                cx.update(|window, _| window.kept_counts().0)
            };
            // As the app draws one: what changed, and nothing for its own sake.
            let passes = |cx: &mut gpui_kit::VisualTestContext| {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                });
                cx.update(|window, cx| window.draw(cx).clear(cx));
            };
            (0..60).for_each(|_| passes(cx));
            let before = drawn(cx);
            now.update(cx, |now, cx| {
                now.push_str(" once");
                cx.notify();
            });
            passes(cx);
            let word = drawn(cx) - before;
            // And as it comes in, a frame at a time.
            (0..4).for_each(|_| passes(cx));
            let fades = drawn(cx) - before - word;
            (0..60).for_each(|_| passes(cx));
            let rests = drawn(cx);
            (0..10).for_each(|_| passes(cx));
            assert_eq!(drawn(cx), rests, "come in, it is still");
            let there = cx
                .update(|window, _| althar_kit::observe::dom(window))
                .len();
            (word, fades, there)
        };
        let (short, long) = (costs(25, false), costs(400, false));
        assert_eq!(
            long, short,
            "parts drawn for a word, and as it fades in; boxes there"
        );
        // The words alone, each time; the frame they come in asks the turn what it holds.
        assert!(long.0 <= 3 && (1..=5).contains(&long.1), "{long:?}");
        // With less motion they are there at once.
        assert_eq!(costs(400, true).1, 0);
    }

    /// Scrolled through what it has said, with the turn drawn again for each step meanwhile, what was drawn goes along as it is:
    /// each message is drawn as it comes near, and not again as others come and go beside it, nor for having moved.
    #[test]
    fn scrolled_as_it_works_what_was_drawn_of_a_turn_goes_along() {
        use althar_kit::css;
        use althar_kit_reads::markdown::Markdown;
        use gpui_kit::{
            AppContext as _, InteractiveElement as _, ParentElement as _, SharedString,
            StatefulInteractiveElement as _, Styled as _, div, point, px,
        };

        use crate::{flow_test::frame, part::IntoEl as _};

        let mut app = app();
        let scroll = gpui_kit::ScrollHandle::new();
        let drawn: std::rc::Rc<std::cell::Cell<usize>> = std::rc::Rc::default();
        let steps = app.update(|cx| cx.new(|_| 0));
        let cx = open(&mut app, {
            let (scroll, drawn, steps) = (scroll.clone(), drawn.clone(), steps.clone());
            move |_, cx| {
                let drawn = drawn.clone();
                // A row of the thread's, drawn again for each step of it.
                let row = css::kept("row", *steps.read(cx) / 3, move |window, cx| {
                    let way = (0..200)
                        .map(|at| {
                            let words =
                                format!("Round {at}: the limiter **wraps** it.\n\n- One\n- Two\n");
                            (SharedString::from(format!("m{at}")), words.into())
                        })
                        .collect();
                    let drawn = drawn.clone();
                    super::WorkedFor::new("worked", "4m")
                        .live(true)
                        .on_the_way(way, move |id, words| {
                            drawn.set(drawn.get() + 1);
                            let id = SharedString::from(format!("way:{id}"));
                            Markdown::new(id, words.clone()).into_any_element()
                        })
                        .into_el(window, cx)
                })
                .travels(true);
                div()
                    .id("thread")
                    .w(px(600.))
                    .h(px(500.))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(row)
                    .into_any_element()
            }
        });
        (0..40).for_each(|_| frame(cx));
        // The window's view, and all it holds itself, is drawn in each of these; a kept part only for its own sake.
        let passes = |cx: &mut gpui_kit::VisualTestContext| {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let to = |at: f32, cx: &mut gpui_kit::VisualTestContext| {
            scroll.set_offset(point(px(0.), px(-at)));
            steps.update(cx, |steps, cx| {
                *steps += 1;
                cx.notify();
            });
            passes(cx);
        };
        (0..30).for_each(|_| to(4_000., cx));
        drawn.set(0);
        (1..=100).for_each(|at| to(4_000. + at as f32 * 24., cx));
        let tall = f32::from(scroll.max_offset().y) / 200.;
        let came = (100. * 24. / tall).ceil() as usize;
        assert!(came > 10, "{came} came near");
        // As it comes near, and as it is next drawn past what shows of it, to go along.
        assert!(
            drawn.get() <= came * 2,
            "{} drawn, as {came} came near",
            drawn.get()
        );
    }

    /// A thread whose last turn has worked for hours, as the app shows it, a word added to it at the end by each `grow`.
    fn hours_long(
        app: &mut gpui_kit::TestAppContext,
        said: gpui_kit::Entity<usize>,
        over: gpui_kit::Entity<althar_kit::text::selection::Selection>,
    ) -> (gpui_kit::ScrollHandle, &mut gpui_kit::VisualTestContext) {
        use althar_kit::{css, text::selection::selectable};
        use althar_kit_reads::markdown::Markdown;
        use gpui_kit::{
            InteractiveElement as _, ParentElement as _, SharedString,
            StatefulInteractiveElement as _, Styled as _, div, px,
        };

        use crate::{flow_test::frame, part::IntoEl as _};

        let scroll = gpui_kit::ScrollHandle::new();
        let cx = open(app, {
            let scroll = scroll.clone();
            move |_, cx| {
                let count = *said.read(cx);
                let row = css::kept("row", count, move |window, cx| {
                    let way = (0..count)
                        .map(|at| {
                            let words =
                                format!("Said ({at}), {}.\n\n- One", "why ".repeat(at % 60));
                            (SharedString::from(format!("m{at}")), words.into())
                        })
                        .collect();
                    super::WorkedFor::new("worked", "2h")
                        .live(true)
                        .on_the_way(way, |id, words| {
                            let id = SharedString::from(format!("way:{id}"));
                            Markdown::new(id, words.clone()).into_any_element()
                        })
                        .into_el(window, cx)
                });
                let page = css::El::new().id("page").element(row.travels(true));
                div()
                    .id("thread")
                    .w(px(600.))
                    .h(px(500.))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(selectable(&over, page))
                    .into_any_element()
            }
        });
        (0..80).for_each(|_| frame(cx));
        (scroll, cx)
    }

    /// Where each message that shows stands, by its number.
    fn stand(cx: &mut gpui_kit::VisualTestContext) -> Vec<(usize, f32)> {
        cx.update(|window, _| althar_kit::observe::dom(window))
            .iter()
            .filter(|one| (0. ..500.).contains(&f32::from(one.bounds.top())))
            .filter_map(|one| {
                let at = one.text.strip_prefix("Said (")?.split(')').next()?;
                Some((at.parse().ok()?, f32::from(one.bounds.top())))
            })
            .collect()
    }

    #[test]
    fn all_of_a_turn_hours_long_is_copied_and_all_between_two_of_its_messages() {
        use althar_kit::text::selection::Selection;
        use gpui_kit::{AppContext as _, Modifiers, MouseButton, point, px};

        use crate::flow_test::frame;

        let mut app = app();
        let over = app.update(|cx| cx.new(|_| Selection::new()));
        let said = app.update(|cx| cx.new(|_| 300));
        let (scroll, cx) = hours_long(&mut app, said, over.clone());
        let copied = |cx: &mut gpui_kit::VisualTestContext| {
            over.update(cx, |over, cx| over.copy(cx));
            (0..3).for_each(|_| frame(cx));
            let copied = cx.update(|_, cx| cx.read_from_clipboard()).expect("a copy");
            let words = copied.text().expect("its words");
            (0..300)
                .filter(|at| words.contains(&format!("({at})")))
                .collect::<Vec<usize>>()
        };
        let press = |at: usize, shift: bool, cx: &mut gpui_kit::VisualTestContext| {
            let (_, top) = (stand(cx).into_iter())
                .find(|(one, _)| *one == at)
                .expect("it shows");
            let on = point(px(30.), px(top + 8.));
            let with = Modifiers {
                shift,
                ..Modifiers::none()
            };
            cx.simulate_mouse_move(on, None, with);
            cx.simulate_mouse_down(on, MouseButton::Left, with);
            frame(cx);
            cx.simulate_mouse_up(on, MouseButton::Left, with);
            frame(cx);
        };
        let shows = |to: f32, cx: &mut gpui_kit::VisualTestContext| {
            scroll.set_offset(point(px(0.), px(-to)));
            (0..4).for_each(|_| frame(cx));
            let all = stand(cx);
            all[all.len() / 2].0
        };
        // From one far up to one far down, none of what is between on the page.
        let first = shows(2_000., cx);
        press(first, false, cx);
        let last = shows(f32::from(scroll.max_offset().y) - 2_000., cx);
        assert!(last > first + 100, "{first} to {last}");
        press(last, true, cx);
        let between = copied(cx);
        assert!(between.contains(&(first + 1)) && between.contains(&(last - 1)));
        assert!(
            between.windows(2).all(|two| two[1] == two[0] + 1),
            "{between:?}"
        );
        assert!(between[0] >= first && between[between.len() - 1] <= last);
        // And all of it, from where it stands, which is where it stays.
        let was = stand(cx);
        over.update(cx, |over, cx| over.select_all(cx));
        frame(cx);
        assert_eq!(copied(cx), (0..300).collect::<Vec<_>>());
        frame(cx);
        assert_eq!(stand(cx), was);
    }

    /// What it goes on to say is under what the person reads, which stays where it is; and come to the end, they are at the end
    /// of what is as tall as it is said to be.
    #[test]
    fn who_reads_a_turn_hours_long_stays_there_as_it_goes_on() {
        use althar_kit::text::selection::Selection;
        use gpui_kit::{AppContext as _, point, px};

        use crate::flow_test::frame;

        let mut app = app();
        let over = app.update(|cx| cx.new(|_| Selection::new()));
        let said = app.update(|cx| cx.new(|_| 200));
        let (scroll, cx) = hours_long(&mut app, said.clone(), over);
        scroll.set_offset(point(px(0.), px(-3_000.)));
        (0..4).for_each(|_| frame(cx));
        let was = stand(cx);
        assert!(was.len() > 3);
        for _ in 0..20 {
            said.update(cx, |said, cx| {
                *said += 1;
                cx.notify();
            });
            frame(cx);
            assert_eq!(stand(cx), was);
        }
        (0..20).for_each(|_| frame(cx));
        let tall = scroll.max_offset().y;
        scroll.scroll_to_bottom();
        (0..6).for_each(|_| frame(cx));
        assert_eq!(scroll.max_offset().y, tall, "no taller, seen");
        assert_eq!(stand(cx).last().map(|(at, _)| *at), Some(219));
    }
}
