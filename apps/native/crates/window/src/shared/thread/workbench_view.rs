//! Where what opens beside a conversation is laid (the renderer's `ConversationFace`, `BoardWorkbench`): beside it, on its
//! workbench; or, for a conversation shown beside its project's board, over the board, against the conversation, which
//! keeps its width. As wide as the person last dragged it, a page, a canvas or a file shown as what it is at a width of
//! its own, being wider than a document.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_kit::css::Module;
use althar_kit::primitives::Edge;
use althar_kit_thread::part::{Held, IntoEl as _};
use althar_kit_thread::task_face::TaskFace;
use althar_kit_thread::workbench::Workbench;
use gpui_kit::{AnyElement, App, IntoElement, RenderOnce, Styled as _, Window, div};

use crate::model::Scope;
use crate::shared::code::bench::{BENCH, BenchWidth, PAGE_BENCH};
use crate::state::Saved;

static PROJECT: Module = Module::new("renderer/features/project/Project.module.css");

/// The least of the board worth leaving beside what is open over it.
const LANE: f64 = 240.;

/// The board a conversation is beside, for what opens to lie over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Over {
    /// How wide the conversation is, which what opens starts from.
    pub talk: f64,
    /// All the board has.
    pub room: f64,
    /// The conversation is on its right.
    pub swapped: bool,
}

#[derive(Default)]
struct Laid {
    over: Cell<Option<Over>>,
    bench: RefCell<Option<AnyElement>>,
    /// Whether the conversation left one there as it was last drawn.
    left: Cell<bool>,
}

/// The place over a project's board: the project says where it is as it draws, whichever conversation of its shows leaves
/// its workbench there, and it is drawn after them.
#[derive(Clone, Default)]
pub struct OverBoard(Rc<Laid>);

impl OverBoard {
    /// Where the board is now; none where the conversation shows without it.
    pub fn set(&self, over: Option<Over>) {
        self.0.over.set(over);
        self.0.bench.take();
    }

    /// Whether the conversation left a panel here as it was last drawn: until it doesn't, the two are drawn together.
    pub fn left(&self) -> bool {
        self.0.left.get()
    }

    /// What was left there, drawn where the project draws this.
    pub fn place(&self) -> Placed {
        Placed(self.clone())
    }
}

#[derive(IntoElement)]
pub struct Placed(OverBoard);

impl RenderOnce for Placed {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let laid = (self.0.0).bench.take();
        laid.unwrap_or_else(|| div().absolute().into_any_element())
    }
}

/// A conversation's workbench: its widths, and where it is laid.
pub struct Benches {
    page: BenchWidth,
    document: BenchWidth,
    board: Option<OverBoard>,
}

impl Benches {
    /// Whether what opens lies over a board, laid there by what holds it.
    pub fn over_a_board(&self) -> bool {
        self.board.is_some()
    }

    pub fn new(saved: &Saved, scope: &Scope) -> Benches {
        Benches {
            page: BenchWidth::unmeasured(saved.clone(), PAGE_BENCH, scope),
            document: BenchWidth::unmeasured(saved.clone(), BENCH, scope),
            board: None,
        }
    }

    /// Shown in a project, whose board it lies over where it shows.
    pub fn over(&mut self, board: OverBoard) {
        self.board = Some(board);
    }

    /// Both are told the window's width, whichever shows: one opened later starts as wide as the window it was made in says,
    /// as the web's. What is drawn goes by it only where one shows, which asks for it itself ([`Self::shows`]).
    fn resized(&self, window: &Window) {
        let width = f64::from(f32::from(window.viewport_size_unasked().width));
        self.page.resized(width);
        self.document.resized(width);
    }

    /// A panel shows, as wide as the window leaves it: what it is beside is drawn again as that is sized.
    fn shows(window: &Window) {
        window.viewport_size();
    }

    /// `panel` on a workbench beside what isn't the conversation, as a task's outputs, and how wide it is.
    pub fn beside(
        &self,
        page: bool,
        window: &mut Window,
        cx: &mut App,
        panel: impl FnOnce(f32, &mut Window, &mut App) -> Option<AnyElement>,
    ) -> Option<(f32, Workbench)> {
        let bench = if page { &self.page } else { &self.document };
        self.resized(window);
        let width = bench.width(None) as f32;
        let (min, max) = (bench.min() as f32, bench.max(None) as f32);
        let panel = panel(width, window, cx)?;
        Self::shows(window);
        Some((width, workbench(bench, width, min, max, panel)))
    }

    /// Lays `panel`, drawn at the width it has, beside `face`'s conversation or over the board; `page`, one as wide as a
    /// page is.
    pub fn lay(
        &self,
        face: TaskFace,
        page: bool,
        window: &mut Window,
        cx: &mut App,
        panel: impl FnOnce(f32, &mut Window, &mut App) -> Option<AnyElement>,
    ) -> TaskFace {
        let bench = if page { &self.page } else { &self.document };
        self.resized(window);
        let over = (self.board.as_ref()).and_then(|board| Some((board, board.0.over.get()?)));
        if let Some(board) = &self.board {
            board.0.left.set(false);
        }
        let Some((board, over)) = over else {
            return match self.beside(page, window, cx, panel) {
                Some((width, bench)) => face.panel_width(width).panel(bench),
                None => face,
            };
        };
        // A sliver of the board beside the panel is of no use: the panel takes it all, as wide as it can be.
        let whole = bench.width(Some(f64::MAX)) > over.room - LANE;
        let max = if whole { over.room } else { over.room - LANE };
        let width = if whole { max } else { bench.width(Some(max)) };
        if let Some(panel) = panel(width as f32, window, cx) {
            Self::shows(window);
            let min = if whole { max } else { bench.min() };
            let class = if over.swapped {
                "over overLeft"
            } else {
                "over"
            };
            let edge = if over.swapped { Edge::Start } else { Edge::End };
            let side = if over.swapped { "right" } else { "left" };
            let bench = workbench(bench, width as f32, min as f32, max as f32, panel)
                .edge(edge)
                .into_el(window, cx)
                .class(&PROJECT, class)
                .style(side, format!("{}px", over.talk))
                .style("width", format!("{width}px"));
            *board.0.bench.borrow_mut() = Some(bench.into_any_element());
            board.0.left.set(true);
        }
        face
    }
}

/// What is open, with the edge that drags it.
fn workbench(bench: &BenchWidth, width: f32, min: f32, max: f32, panel: AnyElement) -> Workbench {
    let (sets, keeps, resets) = (bench.clone(), bench.clone(), bench.clone());
    Workbench::new("workbench", width, min, max)
        .held([Held::Any(panel)])
        .on_width(move |width, _, _| sets.set(f64::from(width)))
        .on_commit(move |width, _, _| keeps.keep(f64::from(width)))
        .on_reset(move |_, _| resets.reset())
}
