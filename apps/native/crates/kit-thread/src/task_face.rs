//! `thread/TaskFace`: a task's face: its thread in a scroller that keeps to its bottom while an answer streams in,
//! the composer under it on the same measure, and a panel beside them where one is open. Scrolled away from the
//! bottom, a pill takes the person back to the latest.
//!
//! `.fades`' mask (the thread fading under a bar that floats over it) is the browser's; the engine draws no mask,
//! so here the thread runs under the bar unfaded, with `.edge`'s shadow where it has scrolled.

use althar_kit::{
    css::{El, Module, el},
    dom::{
        floats::{floats_host, hosting},
        stick::{SLACK, stick_to_bottom},
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, ScrollHandle, ScrollbarGutter, StatefulInteractiveElement as _, Styled as _,
    Window, canvas_again, div, prelude::FluentBuilder as _, px,
};

use crate::{
    furniture::JumpToLatest,
    part::{Held, IntoEl},
    selecting::Selecting,
    thread::ThreadMeasure,
    thread_navigator::{
        ThreadNavigator,
        navigation::{self, ThreadStop},
    },
    virtual_blocks::{Blocks, Place, VirtualBlocks},
};

static STYLES: Module = Module::new("thread/TaskFace/TaskFace.module.css");

/// A task's face.
#[derive(IntoElement)]
pub struct TaskFace {
    id: ElementId,
    children: Vec<Held>,
    composer: Option<AnyElement>,
    panel: Option<AnyElement>,
    panel_width: Option<f32>,
    unseen: Option<u32>,
    under: bool,
    clear_of: f32,
    navigator: Option<ThreadNavigator>,
    blocks: Option<(Blocks, VirtualBlocks)>,
    selecting: Option<Selecting>,
}

/// Room over a thread drawn in part, as `.scroll` pads one drawn whole.
const TOP: f32 = 30.;

/// Room at the thread's end for what floats on the composer's edge: the last of what a thread drawn in part holds
/// ([`TaskFace::blocks`]), which the face puts there itself for one drawn whole.
pub fn clear() -> El {
    // Under the thread's column on the web: no part of its flow, so no gap comes before it.
    el(&STYLES, "clear")
        .attr("aria-hidden", "true")
        .style("margin-top", "0px")
}

impl TaskFace {
    pub fn new(id: impl Into<ElementId>) -> TaskFace {
        TaskFace {
            id: id.into(),
            children: Vec::new(),
            composer: None,
            panel: None,
            panel_width: None,
            unseen: None,
            under: false,
            clear_of: 0.,
            navigator: None,
            blocks: None,
            selecting: None,
        }
    }

    /// The thread drawn in part ([`VirtualBlocks`]), which is the scroller itself, in place of one drawn whole: the pill
    /// that takes the person back to the latest follows it.
    pub fn blocks(mut self, blocks: &Blocks, drawn: VirtualBlocks) -> TaskFace {
        self.blocks = Some((blocks.clone(), drawn));
        self
    }

    /// The thread's words can be selected, and what can be done with those an agent said stands over them.
    pub fn selecting(mut self, selecting: Selecting) -> TaskFace {
        self.selecting = Some(selecting);
        self
    }

    /// The thread, in the scroller, on the measure.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> TaskFace {
        self.children.extend(held);
        self
    }

    /// The composer, under the thread on the same measure.
    pub fn composer(mut self, composer: impl IntoElement) -> TaskFace {
        self.composer = Some(composer.into_any_element());
        self
    }

    /// What is open beside the thread: a document, a table, a step's own thread.
    pub fn panel(mut self, panel: impl IntoElement) -> TaskFace {
        self.panel = Some(panel.into_any_element());
        self
    }

    /// How wide the panel is, where the person has dragged it.
    pub fn panel_width(mut self, width: f32) -> TaskFace {
        self.panel_width = Some(width);
        self
    }

    /// How many things arrived below while the person was scrolled up.
    pub fn unseen(mut self, unseen: u32) -> TaskFace {
        self.unseen = Some(unseen);
        self
    }

    /// How far down what floats over its top edge reaches past where the thread starts, as the coordinator's pill does
    /// (`--thread-under`): the thread starts clear of it.
    pub fn clear_of(mut self, room: f32) -> TaskFace {
        self.clear_of = room;
        self
    }

    /// A bar floats over the thread's top: the thread runs under it.
    pub fn under(mut self, under: bool) -> TaskFace {
        self.under = under;
        self
    }

    /// The thread's navigator, over the scroller's edge, where it isn't the one its blocks give (`blocks`).
    pub fn navigator(mut self, navigator: ThreadNavigator) -> TaskFace {
        self.navigator = Some(navigator);
        self
    }
}

/// What the navigator reads of where the thread is: the stop being read, and whether there is any other place to go.
fn place_of(blocks: &Blocks, stops: &[ThreadStop], cx: &App) -> Place {
    let active = navigation::active(stops, |key| blocks.message_top(key, cx));
    (active, blocks.overflows())
}

/// The navigator of a thread drawn in part: a stop for each message of the person's, which takes them to it.
fn navigator_of(id: impl Into<ElementId>, blocks: &Blocks, cx: &App) -> ThreadNavigator {
    let stops = blocks.thread_stops(cx);
    // As last laid out: until it is again, its list has no place for what it hasn't drawn, nor for its end.
    let (active, overflow) = (blocks.place()).unwrap_or_else(|| place_of(blocks, &stops, cx));
    let blocks = blocks.clone();
    ThreadNavigator::new(id, stops)
        .active(active)
        .overflow(overflow)
        .on_go(move |stop, window, cx| {
            blocks.bring_message(&stop.key, navigation::GO_OFFSET, cx);
            window.refresh();
        })
}

/// Reads where the thread is once it is laid out, and draws the navigator again where that is elsewhere than before.
fn placed(blocks: &Blocks) -> impl IntoElement {
    let blocks = blocks.clone();
    canvas_again(
        move |_, window, cx| {
            let stops = blocks.thread_stops(cx);
            if blocks.set_place(place_of(&blocks, &stops, cx)) {
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0()
}

/// Whether the thread is at its end, as its way down goes by.
fn at_end(blocks: &Blocks) -> bool {
    blocks.follows() || blocks.is_empty()
}

/// Hears, once the list is laid out, that it came to its end, or left it: it finds so only then, after the way down was
/// drawn or not by where it was, and is drawn again.
fn ended(blocks: &Blocks, was: bool) -> impl IntoElement {
    let blocks = blocks.clone();
    canvas_again(
        move |_, window, _| {
            if at_end(&blocks) != was {
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0()
}

impl RenderOnce for TaskFace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for TaskFace {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id.clone();
        let scroll = window
            .use_keyed_state((id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let stick = stick_to_bottom((id.clone(), "stick"), &scroll, SLACK, window, cx);
        let scrolled = self.under
            && match &self.blocks {
                Some((blocks, _)) => blocks.list().scroll_px_offset_for_scrollbar().y < px(0.),
                None => scroll.offset().y < px(0.),
            };
        let at_bottom = match &self.blocks {
            Some((blocks, _)) => at_end(blocks),
            None => stick.at_bottom,
        };

        let (floats, over) = floats_host((id.clone(), "floats"), window, cx);

        let mut area =
            el(&STYLES, "scrollArea").when(scrolled, |area| area.attr("data-scrolled", ""));
        if self.under {
            area = area.child(el(&STYLES, "edge").attr("aria-hidden", "true"));
        }
        let blocks = self.blocks.as_ref().map(|(blocks, _)| blocks.clone());
        area = area.child(match self.blocks {
            // The list is the scroller: its room at the end is the last of its blocks (`clear`).
            Some((_, drawn)) => {
                // Its room at the top scrolls with its blocks, and its scrollbar is the list's own.
                el(&STYLES, if self.under { "scroll fades" } else { "scroll" })
                    .style("padding", "0")
                    .style("overflow", "hidden")
                    .style("scrollbar-gutter", "auto")
                    .element(
                        drawn
                            .top(TOP + self.clear_of)
                            .gutter(ScrollbarGutter::StableBothEdges),
                    )
            }
            None => el(&STYLES, if self.under { "scroll fades" } else { "scroll" })
                .on(div()
                    .id((id.clone(), "scroller"))
                    .overflow_y_scroll()
                    .track_scroll(&scroll))
                .style("--thread-under", format!("{}px", self.clear_of))
                .element(ThreadMeasure::new().held(self.children))
                // Room for what floats on the composer's edge; a child of the scroller, so growing it is followed
                // like the thread growing.
                .child(clear()),
        });
        if let Some(blocks) = &blocks {
            area = area.element(ended(blocks, at_bottom));
        }
        let navigator = match (self.navigator, &blocks) {
            (Some(navigator), _) => Some(navigator),
            (None, Some(blocks)) => {
                area = area.element(placed(blocks));
                Some(navigator_of((id.clone(), "navigator"), blocks, cx))
            }
            (None, None) => None,
        };
        if let Some(navigator) = navigator {
            area = area.element(navigator.kept(window, cx));
        }
        if !at_bottom {
            let jump = JumpToLatest::new((id.clone(), "jump"), move |window, cx| match &blocks {
                Some(blocks) => {
                    blocks.to_bottom();
                    window.refresh();
                }
                None => stick.to_bottom(window, cx),
            })
            .count(self.unseen);
            area = area.child(jump.into_el(window, cx).class(&STYLES, "jump"));
        }
        let mut main = el(&STYLES, "main")
            .attr("data-floats-host", "")
            .style("--composer-floats", format!("{over}px"))
            .id((id.clone(), "main"));
        main = match self.selecting {
            None => main.child(area),
            // What shows of the thread, in the room it has over the composer.
            Some(selecting) => main.element(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(selecting.over((id.clone(), "words"), area)),
            ),
        };
        if let Some(composer) = self.composer {
            main = main.child(
                el(&STYLES, "composer")
                    .element(ThreadMeasure::new().child(hosting(floats, composer))),
            );
        }
        let has_panel = self.panel.is_some();
        let mut face = el(&STYLES, if has_panel { "face hasPanel" } else { "face" }).child(main);
        if let (true, Some(width)) = (has_panel, self.panel_width) {
            face = face.style("--panel-width", format!("{width}px"));
        }
        if let Some(panel) = self.panel {
            face = face.element(panel);
        }
        face
    }
}

#[cfg(test)]
mod window_tests {
    //! The one case of the web's `TaskFaceEdge.test.tsx`: the end of a thread beside what floats on the composer. The
    //! web stubs `ResizeObserver` and `scrollHeight` (jsdom measures nothing); here the thread is laid out, so the
    //! composer's edge grows for real and where the thread's last line stands is read from what is painted.
    //!
    //! The second half of the web's case, a reader who scrolled away keeping their place, is not ported: the test
    //! window's wheel events don't reach the scroller (its `ScrollHandle` is the face's own, and out of reach), so no
    //! reader can be made to scroll away.

    use std::{cell::Cell, rc::Rc};

    use althar_kit::{css::kept::kept, dom::floats::telling_floats};
    use gpui_kit::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
        VisualTestContext, Window, canvas, div, px,
    };

    use super::TaskFace;
    use crate::virtual_blocks::{Block, Blocks, VirtualBlocks};
    use crate::{
        flow_test::{after, app, frame, open},
        part::Held,
    };

    /// Where the line that says `words` stands: its top, as painted, if it is painted.
    fn top(words: &str, cx: &mut VisualTestContext) -> Option<f32> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .find(|line| line.text.contains(words))
                .map(|line| f32::from(line.bounds.top()))
        })
    }

    #[test]
    fn it_follows_the_bottom_when_the_floating_edge_grows() {
        let mut app = app();
        let edge = Rc::new(Cell::new(60.));
        let cx = open(&mut app, {
            let edge = edge.clone();
            move |_, _| {
                let thread = div()
                    .h(px(1500.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .child("last message");
                div()
                    .w(px(700.))
                    .h(px(400.))
                    .child(
                        TaskFace::new("face")
                            .held([Held::any(thread)])
                            .composer(div().h(px(edge.get())).child("Tell the lead")),
                    )
                    .into_any_element()
            }
        });
        after(std::time::Duration::from_millis(600), cx);
        // At the bottom, the edge grows: the reader stays at the bottom, the last line in sight above the composer.
        let composer = top("Tell the lead", cx).expect("the composer");
        let last = top("last message", cx).expect("the last line is in sight at the bottom");
        assert!(last < composer, "{last} {composer}");
        edge.set(160.);
        frame(cx);
        after(std::time::Duration::from_millis(600), cx);
        let composer = top("Tell the lead", cx).expect("the composer");
        let last = top("last message", cx).expect("the last line follows the bottom");
        assert!(last < composer, "{last} {composer}");
    }

    /// The bar's shadow over a thread that runs under it eases in as the thread goes beneath, as the web's `.edge` does.
    #[test]
    fn the_shadow_under_the_bar_eases_in() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(700.))
                .h(px(400.))
                .child(
                    TaskFace::new("face")
                        .under(true)
                        .held([Held::any(div().h(px(1500.)))]),
                )
                .into_any_element()
        });
        let mut seen = Vec::new();
        for _ in 0..20 {
            let edge = cx.update(|window, _| {
                let parts = althar_kit::observe::parts(window);
                parts
                    .iter()
                    .find(|part| part.name == "edge")
                    .map(|part| part.opacity)
            });
            seen.extend(edge);
            after(std::time::Duration::from_millis(16), cx);
        }
        assert!(seen.iter().any(|at| *at > 0. && *at < 1.), "{seen:?}");
        assert_eq!(seen.last(), Some(&1.), "{seen:?}");
    }

    #[test]
    fn a_thread_drawn_whole_scrolls_to_its_very_end() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let thread = div()
                .h(px(1500.))
                .flex()
                .flex_col()
                .justify_end()
                .child(div().h(px(20.)).child("last message"));
            div()
                .w(px(700.))
                .h(px(400.))
                .child(
                    TaskFace::new("face")
                        .under(true)
                        .held([Held::any(thread)])
                        .composer(div().h(px(60.)).child("Tell the lead")),
                )
                .into_any_element()
        });
        after(std::time::Duration::from_millis(600), cx);
        let composer = top("Tell the lead", cx).expect("the composer");
        let last = top("last message", cx).expect("the last line is in sight at the bottom");
        // Its line, the room kept at the thread's end, and the composer's own room over it.
        assert_eq!(composer - last, 20. + 18. + 12.);
    }

    /// A face whose composer comes from the last frame where only the face is drawn anew.
    struct Kept {
        floats: bool,
        /// Where the thread's last line stands: its foot.
        line: Rc<Cell<f32>>,
        composed: Rc<Cell<usize>>,
    }

    impl Render for Kept {
        fn render(&mut self, _: &mut Window, _: &mut Context<Kept>) -> impl IntoElement {
            let (line, composed, floats) = (self.line.clone(), self.composed.clone(), self.floats);
            let last = canvas(
                move |bounds, _, _| line.set(f32::from(bounds.bottom())),
                |_, _, _, _| {},
            );
            let thread = div()
                .h(px(1500.))
                .flex()
                .flex_col()
                .justify_end()
                .child(last.h(px(20.)).w_full());
            let composer = kept("composer", floats, move |window, cx| {
                composed.set(composed.get() + 1);
                let telling = floats
                    .then(|| telling_floats("telling", window, cx))
                    .flatten();
                let edge = telling.map(|telling| {
                    div()
                        .absolute()
                        .bottom_full()
                        .h(px(60.))
                        .w_full()
                        .child(telling)
                });
                div()
                    .relative()
                    .h(px(80.))
                    .children(edge)
                    .into_any_element()
            });
            div().w(px(700.)).h(px(400.)).child(
                TaskFace::new("face")
                    .held([Held::any(thread)])
                    .composer(composer),
            )
        }
    }

    /// The room for what floats on the composer stays while the composer comes from the last frame, and goes with what
    /// floated.
    #[test]
    fn it_keeps_the_room_of_what_floats_on_a_composer_kept() {
        let mut app = app();
        let (line, composed) = (Rc::new(Cell::new(0.)), Rc::new(Cell::new(0)));
        let face = app.update(|cx| {
            cx.new(|_| Kept {
                floats: true,
                line: line.clone(),
                composed: composed.clone(),
            })
        });
        let cx = open(&mut app, {
            let face = face.clone();
            move |_, _| face.clone().into_any_element()
        });
        let settled = std::time::Duration::from_millis(600);
        after(settled, cx);
        let draw = |cx: &mut VisualTestContext| {
            face.update(cx, |_, cx| cx.notify());
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        let (clear, was) = (line.get(), composed.get());
        for _ in 0..4 {
            draw(cx);
            assert_eq!(line.get(), clear);
        }
        assert_eq!(composed.get(), was, "the composer was drawn anew");
        face.update(cx, |face, _| face.floats = false);
        draw(cx);
        after(settled, cx);
        // 60 and the 16 over it, where 18 are left with nothing there.
        assert_eq!(line.get(), clear + 58.);
    }

    /// The coordinator's thread starts clear of the pill over its top edge (`--thread-under`), and scrolls under it.
    #[test]
    fn it_starts_clear_of_what_floats_over_its_top() {
        let starts = |room: f32| {
            let mut app = app();
            let blocks = Blocks::new();
            blocks.set(vec![Block {
                key: "one".into(),
                stop: None,
                items: vec!["one".into()],
            }]);
            let cx = open(&mut app, move |_, _| {
                let list = VirtualBlocks::new(&blocks, |_, _, _| {
                    vec![Held::any(div().child("first message"))]
                });
                div()
                    .w(px(700.))
                    .h(px(400.))
                    .child(
                        TaskFace::new("face")
                            .under(true)
                            .clear_of(room)
                            .blocks(&blocks, list),
                    )
                    .into_any_element()
            });
            after(std::time::Duration::from_millis(600), cx);
            top("first message", cx).expect("the first message")
        };
        assert_eq!(starts(24.) - starts(0.), 24.);
    }
}
