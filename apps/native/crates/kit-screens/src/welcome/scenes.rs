//! The tour's scenes (`Welcome/Scenes.tsx`). Each is made of the real components, holding the demo project's state, with a
//! script that changes that state the way Althar would. Each is drawn at its real size and fits the card's room as it is,
//! made smaller only where the window is small. A scene that arrives with no motion shows how its script ends.

use std::{cell::RefCell, rc::Rc};

use althar_kit::observe::ObservePart as _;
use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::{
        BrandMark, CodeHost, Icon, IconName, ProjectMark,
        brands::Brand,
        vocabulary::{StepState, TaskStatus, ToolState, Verdict},
    },
    motion,
    theme::colour,
};
use althar_kit_board::{PullChip, PullChipProps};
use althar_kit_coordinator::{TaskCard, TaskCardProps};
use althar_kit_setup::review_seal_glyph;
use althar_kit_thread::{
    review::{Review, ReviewProps, ReviewerInfo},
    step_graph::StepGraph,
    you::You,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Hsla, InteractiveElement as _, IntoElement as _, LineCap,
    PathBuilder, PathStyle, Pixels, StrokeOptions, Styled as _, Window, canvas, div, point,
    prelude::FluentBuilder as _, px,
};

use super::{demo, station::played};

static STYLES: Module = Module::new("screens/Welcome/Scenes.module.css");

fn sub(id: &ElementId, name: &'static str) -> ElementId {
    (id.clone(), name).into()
}

fn span(class: &'static str) -> El {
    el(&STYLES, class).tag("span")
}

fn mono(words: &'static str) -> El {
    el(&STYLES, "mono").tag("code").text(words)
}

fn icon(name: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(name).size(size))
}

/* ---- work happens in projects: repositories into it, tasks out of it -------- */

/// Where the pieces of the project's scene stand, as they are laid out, for the lines between them.
#[derive(Clone, Default)]
struct Pieces {
    into: Rc<RefCell<[Bounds<Pixels>; 3]>>,
    hub: Rc<RefCell<Bounds<Pixels>>>,
    out: Rc<RefCell<[Bounds<Pixels>; 3]>>,
}

/// Tells where what holds it is laid out.
fn told(tell: impl Fn(Bounds<Pixels>) + 'static) -> AnyElement {
    canvas(move |bounds, _, _| tell(bounds), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
}

/// What arrives in turn (`.piece`), there once its moment has come.
fn piece(piece: El, on: bool) -> El {
    piece
        .class(&STYLES, "piece")
        .when(on, |piece| piece.class(&STYLES, "pieceOn"))
}

pub fn project(id: &ElementId, instant: bool, window: &mut Window, cx: &mut App) -> El {
    let shown = played(sub(id, "script"), &[500, 1100, 1100], instant, window, cx);
    let pieces = Pieces::default();
    let repositories = demo::repositories()
        .into_iter()
        .enumerate()
        .map(|(at, (name, place, role))| {
            let into = pieces.into.clone();
            piece(el(&STYLES, "small").tag("li"), shown >= 1)
                .id((id.clone(), format!("repository-{at}")))
                .element(told(move |bounds| into.borrow_mut()[at] = bounds))
                .child(
                    span("smallHead")
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(BrandMark::new(Brand::GitHub).size(14.)),
                        )
                        .child(span("smallName").text(name))
                        .child(span("role").text(role)),
                )
                .child(mono(place))
        })
        .collect::<Vec<_>>();
    let tasks = demo::tasks()
        .into_iter()
        .enumerate()
        .map(|(at, (task, title, branch))| {
            let out = pieces.out.clone();
            piece(el(&STYLES, "small").tag("li"), shown >= 3)
                .id((id.clone(), format!("task-{at}")))
                .element(told(move |bounds| out.borrow_mut()[at] = bounds))
                .child(
                    span("smallHead")
                        .child(span("taskNo").text(task))
                        .child(span("smallName").text(title)),
                )
                .child(
                    span("branch")
                        .child(icon(IconName::Branch, 12.))
                        .child(mono(branch)),
                )
        })
        .collect::<Vec<_>>();
    let (name, seed, ink) = demo::PROJECT;
    let hub = pieces.hub.clone();
    let hub = piece(el(&STYLES, "hub"), shown >= 2)
        .id(sub(id, "hub"))
        .element(told(move |bounds| *hub.borrow_mut() = bounds))
        .child(
            span("hubName")
                .element(ProjectMark::new(seed, ink).size(28.))
                .text(name),
        )
        .child(
            el(&STYLES, "has").tag("ul").children(
                demo::has()
                    .into_iter()
                    .map(|(mark, name)| El::new().tag("li").child(icon(mark, 13.)).text(name)),
            ),
        );
    el(&STYLES, "project")
        .child(el(&STYLES, "column").tag("ul").children(repositories))
        .child(hub)
        .child(el(&STYLES, "column").tag("ul").children(tasks))
        .element(links(id, pieces, shown, instant, window, cx))
}

/// How long a line takes to be drawn, and how long after the line before it (`.links path`).
const LINK: f32 = 700.;
const LINK_AFTER: f32 = 90.;

/// The lines: each repository into the project, from edge to edge, and the project out to each task, each drawn from its
/// start as its side arrives.
fn links(
    id: &ElementId,
    pieces: Pieces,
    shown: usize,
    instant: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let still = instant || motion::reduced_motion(cx);
    let now = motion::now(cx);
    // When each side's lines began, once its side has come.
    let mut begun = |side: &'static str, on: bool| -> Option<f32> {
        let since = window.use_keyed_state(sub(id, side), cx, |_, _| None);
        if !on {
            return None;
        }
        let since = since.update(cx, |since, _| *since.get_or_insert(now));
        Some(match still {
            true => f32::MAX,
            false => now.saturating_duration_since(since).as_secs_f32() * 1000.,
        })
    };
    let into = begun("into", shown >= 2);
    let out = begun("out", shown >= 3);
    let whole = LINK + LINK_AFTER * 2.;
    if [into, out].into_iter().flatten().any(|at| at < whole) {
        window.request_animation_frame();
    }
    let ink = colour(cx.theme().tokens.t_3);
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let hub = *pieces.hub.borrow();
            let drawn = |at: f32, i: usize| {
                let t = ((at - LINK_AFTER * i as f32) / LINK).clamp(0., 1.);
                althar_tokens::EASE_OUT.sample(t)
            };
            // Where on the project's side each line meets it: spread round its middle.
            let meets = |i: usize| f32::from(hub.center().y) + (i as f32 - 1.) * 14.;
            let middle = |piece: &Bounds<Pixels>| f32::from(piece.center().y);
            if let Some(at) = into {
                for (i, piece) in pieces.into.borrow().iter().enumerate() {
                    let from = (f32::from(piece.right()), middle(piece));
                    let to = (f32::from(hub.left()), meets(i));
                    curve(from, to, drawn(at, i), ink, window);
                }
            }
            if let Some(at) = out {
                for (i, piece) in pieces.out.borrow().iter().enumerate() {
                    let from = (f32::from(hub.right()), meets(i));
                    let to = (f32::from(piece.left()), middle(piece));
                    curve(from, to, drawn(at, i), ink, window);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// One line, `M from C mid,from mid,to to`, drawn from its start for a share of its length.
fn curve(from: (f32, f32), to: (f32, f32), share: f32, ink: Hsla, window: &mut Window) {
    const PARTS: usize = 48;
    if share <= 0. {
        return;
    }
    let mid = (from.0 + to.0) / 2.;
    let at = |t: f32| {
        let u = 1. - t;
        let bezier = |a: f32, b: f32, c: f32, d: f32| {
            u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d
        };
        (
            bezier(from.0, mid, mid, to.0),
            bezier(from.1, from.1, to.1, to.1),
        )
    };
    let points: Vec<(f32, f32)> = (0..=PARTS).map(|i| at(i as f32 / PARTS as f32)).collect();
    let step = |pair: &[(f32, f32)]| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
    let length: f32 = points.windows(2).map(step).sum();
    let mut left = length * share.min(1.);
    let scale = window.paint_scale();
    let mut path = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: 1.25 * scale.scale,
        line_cap: LineCap::Butt,
        ..StrokeOptions::default()
    }));
    let mapped = |(x, y): (f32, f32)| scale.map_point(point(px(x), px(y)));
    path.move_to(mapped(points[0]));
    for pair in points.windows(2) {
        let long = step(pair);
        if long >= left {
            let part = if long > 0. { left / long } else { 0. };
            path.line_to(mapped((
                pair[0].0 + (pair[1].0 - pair[0].0) * part,
                pair[0].1 + (pair[1].1 - pair[0].1) * part,
            )));
            break;
        }
        path.line_to(mapped(pair[1]));
        left -= long;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/* ---- meet the coordinator: what you asked, its plan, the task it starts ----- */

pub fn coordinator(id: &ElementId, instant: bool, window: &mut Window, cx: &mut App) -> El {
    let t = words().kit.screens.welcome_demo;
    let passed = played(
        sub(id, "script"),
        &[900, 1500, 1100, 1100, 1100],
        instant,
        window,
        cx,
    );
    let replied = passed >= 1;
    let started = passed >= 2;
    // Its steps go by, and it rests on its review.
    let at = match passed {
        0..=2 => 0,
        3 => 1,
        4 => 2,
        _ => 1,
    };
    // A word at a time: each fades in 28 ms after the one before.
    let mut reply = el(&STYLES, "reply").tag("p");
    if replied {
        for (i, word) in t.reply.split(' ').enumerate() {
            let said = El::new()
                .tag("span")
                .id((id.clone(), format!("word-{i}")))
                .style("animation-delay", format!("{}ms", i * 28));
            // The space stands between the words, in the line: a word that moves is a box of its own, whose last space
            // is dropped as a line's is.
            if i > 0 {
                reply = reply.text(" ");
            }
            reply = reply.child(
                if instant {
                    said
                } else {
                    said.class(&STYLES, "word")
                }
                .text(word),
            );
        }
    }
    let steps = demo::steps().map(Into::into).to_vec();
    let card = TaskCard::new(
        sub(id, "card"),
        TaskCardProps {
            task: "418".into(),
            errands: Vec::new(),
            title: t.task.title.into(),
            status: TaskStatus::Running,
            steps,
            at,
            seen: None,
            now: Some(demo::doing(at).into()),
            why: None,
            started: t.just_now.into(),
            lead: demo::leads(),
            effort: None,
            question: false,
            asks: None,
            from: None,
            pr: None,
            fresh: started && !instant,
            found: false,
            text: Default::default(),
        },
    );
    el(&STYLES, "coordinator")
        .child(
            el(&STYLES, "threadHead")
                .child(icon(IconName::Agents, 13.))
                .text(t.coordinator),
        )
        .child(
            el(&STYLES, "thread")
                .element(You::new(sub(id, "you")).at(t.now).said(t.said))
                .child(reply)
                // Its room is held from the start, so the thread doesn't grow as the task arrives.
                .child(
                    El::new()
                        .id(sub(id, if started { "came" } else { "held" }))
                        .when(started && !instant, |card| card.class(&STYLES, "enter"))
                        .style("visibility", if started { "visible" } else { "hidden" })
                        .element(card),
                ),
        )
}

/* ---- agents from different makers: one leads, another's reviews ------------- */

pub fn makers(id: &ElementId, instant: bool, window: &mut Window, cx: &mut App) -> El {
    let beat = played(sub(id, "script"), &[1500, 1500, 1500], instant, window, cx);
    // `StepGraph` takes no class: `.graph` is the box it fills, whose rules reach its own controls.
    el(&STYLES, "makers").child(el(&STYLES, "graph").element(StepGraph::new(
        sub(id, "graph"),
        demo::lanes(),
        vec![demo::asked()],
        demo::looped(beat),
    )))
}

/* ---- reviewed before you see it -------------------------------------------- */

pub fn review(id: &ElementId, instant: bool, window: &mut Window, cx: &mut App) -> El {
    let t = words().kit.screens.welcome_demo;
    let passed = played(
        sub(id, "script"),
        &[1400, 1500, 900, 1100],
        instant,
        window,
        cx,
    );
    let (read, fixed, aside, sealed) = (passed >= 1, passed >= 2, passed >= 3, passed >= 4);
    // A scene that arrives finished has the line rise in all the same, from its first frame: the web's effect shows it once
    // mounted, ahead of the first paint. A transition here would start a frame later, from the first drawn.
    let now = motion::now(cx);
    let arrived = *window
        .use_keyed_state(sub(id, "arrived"), cx, |_, _| now)
        .read(cx);
    let rise = (instant && !motion::reduced_motion(cx))
        .then(|| now.saturating_duration_since(arrived))
        .filter(|elapsed| !motion::ENTER.done(*elapsed))
        .map(|elapsed| motion::ENTER.progress(elapsed));
    if rise.is_some() {
        window.request_animation_frame();
    }
    let review = Review::new(
        sub(id, "review"),
        ReviewProps {
            n: 2,
            of: 4,
            reviewers: vec![ReviewerInfo {
                model: demo::reviews(),
                state: (!read).then_some(ToolState::Running),
                meta: (!read).then(|| t.reviewing.into()),
            }],
            state: if read {
                StepState::Done
            } else {
                StepState::Running
            },
            findings: Some(demo::findings(fixed, aside)),
            verdict: read.then_some(Verdict::Changes),
            took: read.then(|| t.took.into()),
            open: Some(read),
            ..ReviewProps::default()
        },
    );
    el(&STYLES, "review").element(review).child(
        el(&STYLES, "sealed")
            .id(sub(id, "sealed"))
            .on(div().id(sub(id, "sealed-line")))
            .finish(|line| line.part("sealed").into_any_element())
            .when(sealed, |line| line.attr("data-shown", "true"))
            .when_some(rise, |line, progress| {
                line.style("transition", "none")
                    .style("opacity", progress.to_string())
                    .style(
                        "transform",
                        format!("translateY({}px)", 8. * (1. - progress)),
                    )
            })
            .when(!sealed, |line| line.attr("aria-hidden", "true"))
            .element(PullChip::new(PullChipProps {
                host: Some(CodeHost {
                    name: "GitHub".into(),
                    brand: Some(Brand::GitHub),
                }),
                repo: Some("kestrel/api".into()),
                number: 1191,
                ..PullChipProps::default()
            }))
            .child(span("sealedWords").text(t.sealed))
            .child(review_seal_glyph(&demo::seal(), 44., cx)),
    )
}

#[cfg(test)]
mod tests {
    use althar_kit::{Appearance, Theme, observe};
    use gpui_kit::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, TestAppContext,
        TestDispatcher, Window, div, px,
    };

    use super::*;

    struct Scene;

    impl Render for Scene {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Scene>) -> impl IntoElement {
            div()
                .w(px(700.))
                .child(coordinator(&"scene".into(), true, window, cx))
        }
    }

    #[test]
    fn sets_the_coordinators_reply_with_a_space_between_its_words() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
            gpui_kit::base::init(cx);
            althar_kit::fonts::load(cx);
            Theme::set(Appearance::Light, cx);
        });
        let (_, cx) = app.add_window_view(|window, cx| {
            let view = cx.new(|_| Scene);
            gpui_kit::base::Root::new(view, window, cx)
        });
        let painted = cx.update(|window, cx| {
            window.keep_painted_text(true);
            observe::begin_frame(window);
            window.simulate_next_frame(cx);
            window.refresh();
            window.draw(cx).clear(cx);
            observe::painted_text(window)
        });
        let words: Vec<&str> = words().kit.screens.welcome_demo.reply.split(' ').collect();
        let first = (painted.windows(2))
            .position(|two| two[0].text == words[0] && two[1].text == words[1])
            .expect("the reply, a word at a time");
        for two in painted[first..first + words.len()].windows(2) {
            // Those of one line: the next begins on the left again.
            if two[0].bounds.origin.y == two[1].bounds.origin.y {
                let gap = two[1].bounds.left() - two[0].bounds.right();
                assert!(
                    gap > px(1.),
                    "{:?} runs into {:?}",
                    two[0].text,
                    two[1].text
                );
            }
        }
    }
}
