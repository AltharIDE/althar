//! `packages/ui/src/storybook/States.tsx` and its module: a row of one component in each of its states, labelled.
//!
//! The web grid forces hover, focus and pressed on the cells named so, with storybook-addon-pseudo-states; the kit's
//! parts can't be told to show a state yet, so `force` is kept but not applied, and no story here uses it.

use althar_kit::{
    ActiveTheme,
    fonts::Family,
    text::{Line, Tracking, Tracks, Type, Typed, text},
    theme::colour,
};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, BoxShadow, IntoElement, ParentElement, Pixels, Styled, div, point,
    prelude::FluentBuilder as _, px, rgb,
};

use crate::stories::Frame;

/// A state a cell forces on its component, as the web grid does with pseudo-states.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forced {
    Hover,
    Focus,
    Pressed,
}

pub struct StateCell {
    /// The cell's label. A cell named hover, focus or pressed forces that state.
    state: &'static str,
    node: AnyElement,
    /// Force a pointer or focus state on a cell with another name: "checked, hover".
    #[allow(dead_code)]
    force: Option<Forced>,
    /// Stage the component on an ink surface, for tones meant for one.
    dark: bool,
}

impl StateCell {
    pub fn new(state: &'static str, node: impl IntoElement) -> StateCell {
        StateCell {
            state,
            node: node.into_any_element(),
            force: None,
            dark: false,
        }
    }

    #[allow(dead_code)]
    pub fn force(mut self, force: Forced) -> StateCell {
        self.force = Some(force);
        self
    }

    #[allow(dead_code)]
    pub fn dark(mut self) -> StateCell {
        self.dark = true;
        self
    }
}

/// How wide a cell is: compact for a control, wide for a row of them, thread for a part that reads at the thread's
/// width.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatesSize {
    Compact,
    Wide,
    Thread,
}

/// `.compact`, `.wide`, `.thread`: `gap: 10px`.
const GAP: f32 = 10.;
/// `.label`: `font: 500 10.5px/1 var(--mono)`, `letter-spacing: 0.06em`.
const LABEL: Type = Type::new(500., 10.5, Line::Times(1.), Family::Mono);
const LABEL_TRACKING: Tracking = Tracking::Em(0.06);

pub struct States {
    cells: Vec<StateCell>,
    size: StatesSize,
}

impl States {
    pub fn new(cells: Vec<StateCell>) -> States {
        States {
            cells,
            size: StatesSize::Compact,
        }
    }

    #[allow(dead_code)]
    pub fn size(mut self, size: StatesSize) -> States {
        self.size = size;
        self
    }

    /// The grid's columns, as `repeat(auto-fill, minmax(<least>, 1fr))` makes them in a frame this wide: as many as
    /// fit at their least, sharing the width.
    fn columns(&self, width: Pixels) -> u16 {
        let width = f32::from(width);
        let least = match self.size {
            StatesSize::Compact => 150.,
            StatesSize::Wide => 320.,
            // `minmax(min(100%, 660px), 1fr)`
            StatesSize::Thread => width.min(660.),
        };
        (((width + GAP) / (least + GAP)).floor() as u16).max(1)
    }

    pub fn render(self, frame: &Frame, cx: &App) -> AnyElement {
        let theme = cx.theme().tokens;
        let columns = self.columns(frame.width);
        let thread = self.size == StatesSize::Thread;
        div()
            .grid()
            .grid_cols(columns)
            .gap(px(GAP))
            // `.thread { align-items: start }`; the others stretch a row's cells to its tallest.
            .when(thread, |grid| grid.items_start())
            .children(self.cells.into_iter().map(|cell| {
                let mut stage = div().min_h(px(30.));
                stage = if thread {
                    // `.thread .stage`: a block at the thread's measure, less a turn's gutter.
                    stage.block().max_w(px(tokens::MEASURE - 56.))
                } else {
                    stage.flex().items_center().gap(px(8.))
                };
                if cell.dark {
                    stage = stage.m(px(-4.)).p(px(4.)).rounded(px(8.)).bg(rgb(0x1d1c21));
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(tokens::R_LG))
                    .bg(colour(theme.n_2))
                    .shadow(vec![BoxShadow {
                        color: colour(theme.line),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(1.),
                        inset: true,
                    }])
                    .child(
                        div()
                            .type_style(LABEL)
                            .text_color(colour(theme.t_3))
                            // `text-transform: uppercase`
                            .child(text(cell.state.to_uppercase()))
                            .tracking(LABEL_TRACKING),
                    )
                    .child(
                        // `.stage > * { min-width: 0 }`: a part as wide as its cell shrinks to it. A GPUI parent can't
                        // style its child, so the child sits in a box that can.
                        stage.child(div().flex().flex_col().min_w(px(0.)).child(cell.node)),
                    )
            }))
            .into_any_element()
    }
}
