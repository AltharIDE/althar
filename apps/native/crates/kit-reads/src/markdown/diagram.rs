//! `thread/Markdown/Diagram`: a ```mermaid block, drawn. Mermaid is a web library with no counterpart here, so what
//! draws a diagram is the host's ([`Diagrams`], on the web `drawDiagram.ts` in the page itself): the app has its web
//! helper draw it, the gallery reads what `bun run diagrams` drew. It hands back the drawing's shapes, painted as a
//! picture ([`Picture`]), and its words, set here as text in the kit's own faces ([`DiagramWords`]), so they are as
//! sharp, and as readable to what reads the window, as the words around them.

use std::{collections::VecDeque, rc::Rc};

use althar_kit::{
    ActiveTheme, Appearance,
    css::{El, Module, el},
    engine,
    foundations::{IconName, picture::Picture},
    primitives::{ActionButton, ActionSize, CopyButton, Problem, ProblemSize, Tooltip},
};
use althar_tokens::{Rgba, Theme as Tokens};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, Global, InteractiveElement as _, IntoElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Task, Window, div,
};
use serde::Deserialize;

use super::draw::code_block;
use crate::{
    lightbox::Lightbox,
    shell::{ImageRef, ImageView},
};

static STYLES: Module = Module::new("thread/Markdown/Markdown.module.css");

/// How much larger a diagram opens than the thread draws it.
const BIGGER: f32 = 1.6;
const PAD: f32 = 48.;
/// How many drawings are kept: a message and the panel can show the same diagram, and a thread draws again as it
/// scrolls back.
const KEPT: usize = 24;

/// The kit's colours a diagram is drawn in (`DiagramColours`), which mermaid works its shades out from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiagramColours {
    pub dark: bool,
    /// The sheet it sits on.
    pub paper: Rgba,
    /// A shape's fill, its edge, and the words in it.
    pub fill: Rgba,
    pub edge: Rgba,
    pub ink: Rgba,
    /// Secondary words, and the lines between shapes.
    pub ink2: Rgba,
    pub line: Rgba,
    /// A second and third fill, for clusters, alternating rows and notes.
    pub fill2: Rgba,
    pub fill3: Rgba,
}

impl DiagramColours {
    /// The tokens a diagram takes in `appearance`: shapes sit a step off the sheet, darker on paper, lighter at night,
    /// where raised means lighter.
    pub fn of(appearance: Appearance) -> DiagramColours {
        let dark = appearance == Appearance::Dark;
        let tokens: &Tokens = appearance.tokens();
        DiagramColours {
            dark,
            paper: tokens.paper,
            fill: if dark { tokens.n_4 } else { tokens.n_2 },
            edge: tokens.n_5,
            ink: tokens.t_1,
            ink2: tokens.t_2,
            line: tokens.t_3,
            fill2: if dark { tokens.n_5 } else { tokens.n_4 },
            fill3: tokens.n_3,
        }
    }
}

/// A line of a diagram's words, by its box in the drawing.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DiagramWords {
    pub text: SharedString,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub size: f32,
    pub weight: f32,
    /// `#rrggbbaa`.
    pub color: SharedString,
    pub italic: bool,
}

/// A diagram as its host drew it: its shapes as an SVG document, its words, and its own size.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DrawnDiagram {
    pub svg: SharedString,
    pub width: f32,
    pub height: f32,
    pub words: Vec<DiagramWords>,
}

/// A drawing, or mermaid's own error where the source isn't a diagram.
pub type DiagramResult = Result<Rc<DrawnDiagram>, SharedString>;

/// Draws the diagram a source says in the kit's colours, its words measured at the display's scale it is shown at. One
/// drawn stays as it is on a display of another scale, as the web's does.
pub type DrawDiagram = Rc<
    dyn Fn(SharedString, DiagramColours, f32, &mut App) -> Task<Result<DrawnDiagram, SharedString>>,
>;

/// Told that a diagram is coming, and the scale of the display it will be on.
type GetReady = Rc<dyn Fn(f32, &mut App)>;

/// What draws the app's diagrams, and what it drew last. Without one, a diagram stays its source.
pub struct Diagrams {
    draw: DrawDiagram,
    ready: Option<GetReady>,
    kept: VecDeque<((bool, SharedString), DiagramResult)>,
}

impl Global for Diagrams {}

impl Diagrams {
    /// Has `draw` draw every diagram from now on.
    pub fn set(
        draw: impl Fn(
            SharedString,
            DiagramColours,
            f32,
            &mut App,
        ) -> Task<Result<DrawnDiagram, SharedString>>
        + 'static,
        cx: &mut App,
    ) {
        cx.set_global(Diagrams {
            draw: Rc::new(draw),
            ready: None,
            kept: VecDeque::new(),
        });
    }

    /// Has `ready` told that a diagram is coming, for what draws it to be there by then. Said after [`Diagrams::set`].
    pub fn get_ready_by(ready: impl Fn(f32, &mut App) + 'static, cx: &mut App) {
        cx.global_mut::<Diagrams>().ready = Some(Rc::new(ready));
    }

    /// A diagram is coming: its block is still streaming in.
    pub fn soon(scale: f32, cx: &mut App) {
        let ready = (cx.try_global::<Diagrams>()).and_then(|diagrams| diagrams.ready.clone());
        if let Some(ready) = ready {
            ready(scale, cx);
        }
    }

    fn found(&self, dark: bool, source: &SharedString) -> Option<DiagramResult> {
        self.kept
            .iter()
            .find(|((kept_dark, kept), _)| *kept_dark == dark && kept == source)
            .map(|(_, result)| result.clone())
    }

    fn keep(&mut self, dark: bool, source: SharedString, result: DiagramResult) {
        self.kept.retain(|(key, _)| *key != (dark, source.clone()));
        self.kept.push_back(((dark, source), result));
        if self.kept.len() > KEPT {
            self.kept.pop_front();
        }
    }
}

/// Whether a fenced block names mermaid as its language.
pub(super) fn is_diagram(lang: Option<&str>) -> bool {
    lang.is_some_and(|lang| lang.trim().eq_ignore_ascii_case("mermaid"))
}

/// Whether a fenced block is closed, from how it is written: one still streaming in has no closing fence yet, and is
/// shown as its source until it has.
pub(super) fn closed_fence(raw: &str) -> bool {
    let raw = raw.trim_end();
    let Some((_, last)) = raw.rsplit_once('\n') else {
        return false;
    };
    let last = last.trim_start_matches([' ', '>']);
    last.len() >= 3 && (last.chars().all(|c| c == '`') || last.chars().all(|c| c == '~'))
}

/// The frame a diagram opens in: its shape, but never so long or so tall that it is a sliver, the drawing scrolling
/// inside it instead of shrinking to fit.
fn big_frame(drawn: &DrawnDiagram) -> (f32, f32) {
    let width = drawn.width * BIGGER + PAD;
    let height = drawn.height * BIGGER + PAD;
    (
        width.max(height / 1.5).round(),
        height.max(width / 3.).round(),
    )
}

/// The drawing at `scale` of its own size: its shapes, and its words over them where they stood.
fn drawing(drawn: &DrawnDiagram, scale: f32) -> El {
    let mut svg = El::new()
        .tag("svg")
        .style("position", "relative")
        .style("width", format!("{}px", drawn.width * scale))
        .style("height", format!("{}px", drawn.height * scale))
        .child(
            El::new()
                .style("position", "absolute")
                .style("inset", "0")
                .element(Picture::new(drawn.svg.clone())),
        );
    for words in &drawn.words {
        svg = svg.child(
            El::new()
                .style("position", "absolute")
                .style("left", format!("{}px", words.x * scale))
                .style("top", format!("{}px", words.y * scale))
                .style("font-size", format!("{}px", words.size * scale))
                .style("line-height", format!("{}px", words.height * scale))
                .style("font-weight", format!("{}", words.weight))
                .style("color", words.color.clone())
                .style("white-space", "nowrap")
                .style("font-style", if words.italic { "italic" } else { "normal" })
                .text(words.text.clone()),
        );
    }
    svg
}

#[derive(Default)]
struct Kept {
    /// What was drawn last, with its source; it stays as the theme changes, until the other theme's is ready.
    shown: Option<(SharedString, DiagramResult)>,
    /// What was asked for last.
    asked: Option<(bool, SharedString)>,
    /// It was said to be coming.
    coming: bool,
    as_source: bool,
    big: bool,
}

/// A ```mermaid block, drawn: its source until the block is closed and drawn, then the diagram at its own size,
/// scrolling sideways where it is wider than the thread, with a switch to its source, its copy, and a way to open it
/// bigger. Where mermaid can't draw it, its source with mermaid's error under it.
#[derive(IntoElement)]
pub(super) struct Diagram {
    pub id: ElementId,
    pub source: SharedString,
    /// The block is closed: a message still streaming shows it as source.
    pub done: bool,
}

impl Diagram {
    /// Asks for the drawing where it wasn't, and takes it once it comes.
    fn ask(&self, kept: &Entity<Kept>, scale: f32, cx: &mut App) {
        if !self.done && !kept.read(cx).coming {
            kept.update(cx, |kept, _| kept.coming = true);
            Diagrams::soon(scale, cx);
        }
        if !self.done || self.source.trim().is_empty() || !cx.has_global::<Diagrams>() {
            return;
        }
        let appearance = cx.theme().appearance;
        let dark = appearance == Appearance::Dark;
        let source = self.source.clone();
        if kept.read(cx).asked.as_ref() == Some(&(dark, source.clone())) {
            return;
        }
        let first = kept.read(cx).asked.is_none();
        kept.update(cx, |kept, cx| {
            kept.asked = Some((dark, source.clone()));
            if first {
                engine::follow(cx);
            }
        });
        if let Some(result) = cx.global::<Diagrams>().found(dark, &source) {
            kept.update(cx, |kept, _| kept.shown = Some((source, result)));
            return;
        }
        let draw = cx.global::<Diagrams>().draw.clone();
        let drawing = draw(source.clone(), DiagramColours::of(appearance), scale, cx);
        let kept = kept.downgrade();
        cx.spawn(async move |cx| {
            let result: DiagramResult = drawing.await.map(Rc::new);
            cx.update(|cx| {
                cx.global_mut::<Diagrams>()
                    .keep(dark, source.clone(), result.clone());
                let _ = kept.update(cx, |kept, cx| {
                    // another was asked for since: that one's drawing is on its way
                    if kept.asked.as_ref() == Some(&(dark, source.clone())) {
                        kept.shown = Some((source, result));
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }
}

impl RenderOnce for Diagram {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = althar_words::words().kit.thread.diagram;
        let child = |name: &'static str| ElementId::from((self.id.clone(), name));
        let kept = window.use_keyed_state(child("diagram"), cx, |_, _| Kept::default());
        self.ask(&kept, window.scale_factor(), cx);
        let (shown, as_source, big) = {
            let kept = kept.read(cx);
            let shown = kept
                .shown
                .as_ref()
                .filter(|(source, _)| *source == self.source)
                .map(|(_, result)| result.clone());
            (shown, kept.as_source, kept.big)
        };
        let drawn = match shown {
            None => {
                let block = code_block(child("copy"), &self.source, None);
                // What draws it is still downloading: said under the source, which stays to be read.
                let said = (self.done && kept.read(cx).asked.is_some())
                    .then(|| engine::coming(cx))
                    .flatten();
                return match said {
                    None => block,
                    Some(said) => block.child(
                        el(&STYLES, "diagramError")
                            .on(div().id(child("coming")).role(Role::Note))
                            .observed()
                            .child(El::new().text(said)),
                    ),
                };
            }
            Some(Err(why)) => {
                return code_block(child("copy"), &self.source, None).child(
                    el(&STYLES, "diagramError")
                        .on(div().id(child("error")).role(Role::Note))
                        .observed()
                        .element(Problem::new(child("problem"), t.failed).size(ProblemSize::Small))
                        .child(El::new().tag("pre").text(why)),
                );
            }
            Some(Ok(drawn)) => drawn,
        };
        let switch = {
            let kept = kept.clone();
            ActionButton::new(
                child("switch"),
                if as_source { t.diagram } else { t.source },
            )
            .size(ActionSize::Small)
            .on_click(move |_, _, cx| {
                kept.update(cx, |kept, cx| {
                    kept.as_source = !kept.as_source;
                    cx.notify();
                });
            })
        };
        let set_big = move |kept: &Entity<Kept>, big: bool, cx: &mut App| {
            kept.update(cx, |kept, cx| {
                kept.big = big;
                cx.notify();
            });
        };
        let mut corner = el(&STYLES, "copy")
            .tag("span")
            .id(child("corner"))
            .element(switch);
        if !as_source {
            let kept = kept.clone();
            let bigger = ActionButton::icon_only(child("bigger"), IconName::Expand, t.bigger)
                .on_click(move |_, _, cx| set_big(&kept, true, cx));
            corner = corner.element(Tooltip::new(child("bigger-tip"), bigger, t.bigger));
        }
        corner = corner
            .element(CopyButton::new(child("copy"), self.source.clone()).ghost(true))
            // the web's CopyButton says what it did in a span beside it, which the corner's gap spaces
            .child(El::new().tag("span").attr("aria-live", "polite"));
        let mut block = el(&STYLES, "block drawing")
            .attr("data-view", if as_source { "source" } else { "diagram" })
            .child(if as_source {
                El::new()
                    .tag("pre")
                    .child(El::new().tag("code").text(self.source.clone()))
            } else {
                el(&STYLES, "diagram")
                    .on(div()
                        .id(child("drawing"))
                        .role(Role::Image)
                        .aria_label(t.name))
                    .observed()
                    .child(drawing(&drawn, 1.))
            })
            .child(corner);
        if big {
            let (width, height) = big_frame(&drawn);
            let id = child("big-drawing");
            let view = ImageView::new(move |_, _| -> AnyElement {
                el(&STYLES, "bigDiagram")
                    .on(div().id(id.clone()).role(Role::Image).aria_label(t.name))
                    .observed()
                    .style("--dw", format!("{}px", drawn.width * BIGGER))
                    .style("--dh", format!("{}px", drawn.height * BIGGER))
                    // As tall as the drawing where the room isn't: the web's automatic margins centre what fits, and never
                    // push the start of what doesn't out of reach, as the layout engine's do.
                    .child(
                        El::new()
                            .style("flex", "none")
                            .style("align-self", "flex-start")
                            .style("display", "flex")
                            .style("min-width", "100%")
                            .style("min-height", "100%")
                            .child(drawing(&drawn, BIGGER)),
                    )
                    .into_any_element()
            });
            let image = ImageRef {
                name: t.name.into(),
                width: Some(width),
                height: Some(height),
                view: Some(view),
                ..ImageRef::default()
            };
            block = block.element(Lightbox::new(child("big"), vec![image], move |_, cx| {
                set_big(&kept, false, cx);
            }));
        }
        block
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, time::Duration};

    use super::*;
    use crate::{
        harness::{after, app, click, frame, nodes, open},
        markdown::Markdown,
    };

    const SOURCE: &str = "flowchart LR\n  a[Ask] --> b[Plan]";

    #[test]
    fn a_diagram_is_named_in_any_case() {
        assert!(is_diagram(Some("mermaid")));
        assert!(is_diagram(Some(" Mermaid ")));
        assert!(!is_diagram(Some("ts")));
        assert!(!is_diagram(None));
    }

    #[test]
    fn a_fence_is_closed_by_its_last_line() {
        assert!(closed_fence("```mermaid\nflowchart LR\n```"));
        assert!(closed_fence("~~~mermaid\nflowchart LR\n~~~\n"));
        assert!(closed_fence("```mermaid\n> flowchart LR\n> ```"));
        assert!(!closed_fence("```mermaid\nflowchart LR"));
        assert!(!closed_fence("```mermaid\nflowchart LR\n``"));
        assert!(!closed_fence("```mermaid"));
    }

    #[test]
    fn it_opens_in_a_frame_that_is_no_sliver() {
        let drawn = |width, height| DrawnDiagram {
            width,
            height,
            ..DrawnDiagram::default()
        };
        assert_eq!(big_frame(&drawn(100., 100.)), (208., 208.));
        assert_eq!(big_frame(&drawn(1000., 20.)), (1648., 549.));
        assert_eq!(big_frame(&drawn(20., 1000.)), (1099., 1648.));
    }

    /// A host that draws what it is asked, and says what it was asked.
    fn host(cx: &mut App) -> Rc<RefCell<Vec<(SharedString, bool)>>> {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let told = asked.clone();
        Diagrams::set(
            move |source, colours, _, _| {
                told.borrow_mut().push((source.clone(), colours.dark));
                Task::ready(match source.contains("broken") {
                    true => Err("Parse error on line 1".into()),
                    false => Ok(DrawnDiagram {
                        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"/>"#
                            .into(),
                        width: 80.,
                        height: 40.,
                        words: Vec::new(),
                    }),
                })
            },
            cx,
        );
        asked
    }

    fn names(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        nodes(cx)
            .iter()
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect()
    }

    #[test]
    fn a_closed_block_is_drawn_and_turns_to_its_source_and_back() {
        let mut app = app();
        let asked = app.update(host);
        let cx = open(&mut app, |_, _| {
            Markdown::new("md", format!("```mermaid\n{SOURCE}\n```")).into_any_element()
        });
        after(Duration::from_millis(16), cx);
        assert!(names(cx).contains(&"Diagram".to_owned()), "{:?}", names(cx));
        let press = |name: &str, cx: &mut gpui_kit::VisualTestContext| {
            let found = nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
                .unwrap_or_else(|| panic!("a button {name}"));
            click(found.bounds.center(), cx);
        };
        let drawn = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx).iter().any(|node| node.node.role() == Role::Image)
        };
        press("Source", cx);
        assert!(!drawn(cx));
        press("Diagram", cx);
        assert!(drawn(cx));
        // asked once, however many frames showed it
        assert_eq!(asked.borrow().len(), 1);
    }

    #[test]
    fn a_block_still_streaming_is_its_source_and_is_said_to_be_coming() {
        let mut app = app();
        let asked = app.update(host);
        let coming = Rc::new(RefCell::new(Vec::new()));
        let told = coming.clone();
        app.update(|cx| Diagrams::get_ready_by(move |scale, _| told.borrow_mut().push(scale), cx));
        let cx = open(&mut app, |_, _| {
            Markdown::new("md", format!("```mermaid\n{SOURCE}")).into_any_element()
        });
        after(Duration::from_millis(16), cx);
        frame(cx);
        // What draws it hears that it is coming, once, and the scale of the display it will be on.
        let scale = cx.update(|window, _| window.scale_factor());
        assert_eq!(*coming.borrow(), [scale]);
        assert!(asked.borrow().is_empty());
        assert!(!nodes(cx).iter().any(|node| node.node.role() == Role::Image));
    }

    #[test]
    fn one_whose_engine_is_downloading_says_how_far_it_is_under_its_source() {
        let mut app = app();
        app.update(|cx| {
            Diagrams::set(
                |_, _, _, cx| cx.background_executor().spawn(std::future::pending()),
                cx,
            )
        });
        let cx = open(&mut app, |_, _| {
            Markdown::new("md", format!("```mermaid\n{SOURCE}\n```")).into_any_element()
        });
        let notes = |cx: &mut gpui_kit::VisualTestContext| {
            let all = nodes(cx).into_iter();
            all.filter(|node| node.node.role() == Role::Note).count()
        };
        after(Duration::from_millis(16), cx);
        assert_eq!(notes(cx), 0);
        cx.update(|_, cx| {
            engine::says(
                Some(engine::Coming::Getting {
                    got: 40,
                    total: 100,
                }),
                cx,
            )
        });
        frame(cx);
        assert_eq!(notes(cx), 1);
        cx.update(|_, cx| engine::says(None, cx));
        frame(cx);
        assert_eq!(notes(cx), 0);
    }

    #[test]
    fn one_mermaid_cannot_read_says_so_under_its_source() {
        let mut app = app();
        app.update(host);
        let cx = open(&mut app, |_, _| {
            Markdown::new("md", "```mermaid\nbroken\n```").into_any_element()
        });
        after(Duration::from_millis(16), cx);
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::Note));
        assert!(!nodes(cx).iter().any(|node| node.node.role() == Role::Image));
    }

    #[test]
    fn it_is_drawn_again_in_the_other_theme() {
        let mut app = app();
        let asked = app.update(host);
        let cx = open(&mut app, |_, _| {
            Markdown::new("md", format!("```mermaid\n{SOURCE}\n```")).into_any_element()
        });
        after(Duration::from_millis(16), cx);
        cx.update(|_, cx| althar_kit::Theme::set(Appearance::Dark, cx));
        frame(cx);
        let dark: Vec<bool> = asked.borrow().iter().map(|(_, dark)| *dark).collect();
        assert_eq!(dark, [false, true]);
    }
}
