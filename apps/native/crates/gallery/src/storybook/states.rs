//! `packages/ui/src/storybook/States.tsx` and its module: a row of one component in each of its states, labelled.
//!
//! A cell named hover, focus or pressed (or given `force`) forces that state on the parts the story's
//! `parameters.pseudo` picks in it (`[data-force='hover'] > :first-child:is(button, a)`), as storybook-addon-pseudo-
//! states does on the web: its node is made inside a forcer of those rules (`althar_kit::forced`), so the part shows
//! the state with the same code as when the pointer is on it. A story that names no `pseudo` forces nothing, as on
//! the web.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    fonts::Family,
    forced, observe,
    text::{Case, Line, Tracking, Type, Typed},
    theme::colour,
};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Element, ElementId, GlobalElementId, GridRepetition,
    GridTrack, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Styled, TrackMax,
    TrackMin, TrackSize, Window, div, point, prelude::FluentBuilder as _, px, rgb,
};

use crate::{
    data::{ElementKind, Value},
    tree::{CELL, CellForcer, Props},
};

/// `.compact`, `.wide`, `.thread`: `gap: 10px`.
const GAP: f32 = 10.;
/// `.label`: `font: 500 10.5px/1 var(--mono)`, `letter-spacing: 0.06em`.
const LABEL: Type = Type::new(500., 10.5, Line::Times(1.), Family::Mono);
const LABEL_TRACKING: Tracking = Tracking::Em(0.06);
/// The states a cell forces by its name.
const FORCED: &[&str] = &["hover", "focus", "pressed"];

/// How wide a cell is: compact for a control, wide for a row of them, thread for a part that reads at the thread's
/// width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
    Compact,
    Wide,
    Thread,
}

/// The grid's columns, `repeat(auto-fill, minmax(<least>, 1fr))`: laid out as CSS does, so a grid as wide as what
/// it holds (a flex item, a story in the middle of its page) has the one column CSS gives it.
fn columns(least: f32) -> GridTrack {
    GridTrack::Repeat(
        GridRepetition::AutoFill,
        vec![TrackSize::minmax(
            TrackMin::Fixed(px(least).into()),
            TrackMax::Fr(1.),
        )],
    )
}

/// A column's least width, `minmax(<least>, 1fr)`'s, in a grid this wide.
fn least(size: Size, width: f32) -> f32 {
    match size {
        Size::Compact => 150.,
        Size::Wide => 320.,
        // `minmax(min(100%, 660px), 1fr)`
        Size::Thread => width.min(660.),
    }
}

/// `<States cells={…} size={…} />`.
pub fn build(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = props.theme();
    let size = match props.str("size") {
        Some("wide") => Size::Wide,
        Some("thread") => Size::Thread,
        _ => Size::Compact,
    };
    // How wide the grid was laid out last frame; the frame's width until then.
    let measured = window
        .use_keyed_state((props.id(), "width"), cx, |_, _| Rc::new(Cell::new(None)))
        .read(cx)
        .clone();
    let width = measured.get().unwrap_or(props.frame().width);
    let thread = size == Size::Thread;
    let measure = props
        .var("--measure")
        .and_then(|measure| props.css_px(&measure))
        .unwrap_or(tokens::MEASURE);
    let drawing = props.scope().drawing().clone();
    let grid = div()
        .grid()
        .grid_template_columns([columns(least(size, f32::from(width)))])
        .gap(px(GAP))
        // `.thread { align-items: start }`; the others stretch a row's cells to its tallest.
        .when(thread, |grid| grid.items_start())
        .children(
            props
                .list("cells")
                .into_iter()
                .enumerate()
                .map(|(nth, cell)| {
                    let state = cell.str("state").unwrap_or_default();
                    let force = cell
                        .str("force")
                        .or_else(|| FORCED.contains(&state).then_some(state));
                    let mut stage = div().min_h(px(30.));
                    stage = if thread {
                        // `.thread .stage`: a block at the thread's measure, less a turn's gutter.
                        stage.block().max_w(px(measure - 56.))
                    } else {
                        stage.flex().items_center().gap(px(8.))
                    };
                    if cell.bool("dark") {
                        // `.dark`'s padding is inside the stage's 30px (`box-sizing: border-box`); GPUI's `min_h` is the
                        // content's, so the content's least is what the padding leaves.
                        stage = stage
                            .min_h(px(30. - 8.))
                            .m(px(-4.))
                            .p(px(4.))
                            .rounded(px(8.))
                            .bg(rgb(0x1d1c21));
                    }
                    // `.stage > * { min-width: 0 }`: a part as wide as its cell shrinks to it. A GPUI parent can't style its
                    // child, so each child sits in a box that can; a fragment's nodes are each the stage's child, set apart
                    // by its gap.
                    let nodes = cell.nodes("node");
                    // In a block at the thread's measure, the thread's parts stand as elements of its tree, whose margins
                    // meet as they do under the web's stage.
                    #[cfg(feature = "thread")]
                    let (nodes, parts) = match thread {
                        true => (Vec::new(), Some(nodes)),
                        false => (nodes, None),
                    };
                    #[cfg(feature = "thread")]
                    let stage = stage.children(parts.map(|nodes| {
                        althar_kit_thread::part::lazy(move |window, cx| {
                            crate::stories::thread::flow::column(nodes, window, cx)
                        })
                    }));
                    let stage = stage.children(nodes.into_iter().map(|node| {
                        // A part that grows in the stage (`style={{ flex: 1 }}`) grows its box with it, and grows along the
                        // stage's row inside it.
                        let grows = grows(node.value());
                        // One as wide as the stage (`width: 100%`, in its own style or its root's class) makes its box so:
                        // the share is of the stage, which the box stands between it and.
                        let fills = fills(node.value());
                        // A part given a width of its own (`width={160}`) gives way where its cell is narrower, as a flex
                        // item with no least width does: along a row of its own, where a column would hold it to its width.
                        let sized = sized(node.value());
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.))
                            .when(sized, |item| item.flex_row())
                            .when(grows, |item| item.flex_1().flex_row())
                            .when(fills && !grows, |item| item.w_full())
                            .child(node)
                    }));
                    let rules = force
                        .map(|force| drawing.pseudo.for_cell(Some(force)))
                        .unwrap_or_default();
                    // `<div className={s.stage} data-force={…}>`, which the selectors start from.
                    let stage = observe::dom_element(
                        stage.into_any_element(),
                        observe::DomSaid {
                            tag: "div".into(),
                            classes: vec!["stage".into()],
                            attrs: (force
                                .map(|force| ("data-force".into(), force.to_owned().into())))
                            .into_iter()
                            .chain([(CELL.into(), cell.scope().path().to_string().into())])
                            .collect(),
                            place: (usize::MAX, nth as u32),
                            ..Default::default()
                        },
                    );
                    let stage = match rules.is_empty() {
                        true => stage.into_any_element(),
                        false => forced::scope(
                            Rc::new(
                                CellForcer::new(
                                    cell.scope().path().as_ref().into(),
                                    rules,
                                    drawing.counts.clone(),
                                )
                                .held(drawing.pseudo.held.get()),
                            ),
                            stage,
                        )
                        .into_any_element(),
                    };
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
                                .tracking(LABEL_TRACKING)
                                .text_color(colour(theme.t_3))
                                // `text-transform: uppercase`
                                .child(Case::Upper.of(state)),
                        )
                        .child(stage)
                }),
        );
    Width {
        inner: grid.into_any_element(),
        measured,
        used: width,
    }
    .into_any_element()
}

/// The grid, keeping the width it was laid out at for the next frame's columns, and asking for that frame when it
/// differs from the width it was drawn for.
struct Width {
    inner: AnyElement,
    measured: Rc<Cell<Option<Pixels>>>,
    used: Pixels,
}

impl Element for Width {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.inner.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.measured.set(Some(bounds.size.width));
        if (bounds.size.width - self.used).abs() > px(0.5) {
            window.request_animation_frame();
        }
        self.inner.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner.paint(window, cx);
    }
}

/// Whether a cell's part is as wide as its stage: its own `style`, or its root's own class, sets `width: 100%`.
fn fills(node: Option<&Value>) -> bool {
    let Some(Value::Element(element)) = node else {
        return false;
    };
    // A story's own component is what it renders (`Peek`, a div as wide as the stage round a peek).
    if let ElementKind::Local(Some(rendered)) = &element.kind {
        return fills(Some(rendered));
    }
    match element
        .props
        .get("style")
        .and_then(|style| style.get("width"))
    {
        Some(Value::String(text)) => text.trim() == "100%",
        Some(_) => false,
        None => element.placing.as_deref().is_some_and(|placing| {
            placing.split(';').any(|declaration| {
                let mut parts = declaration.splitn(2, ':');
                parts.next().map(str::trim) == Some("width")
                    && parts.next().map(str::trim) == Some("100%")
            })
        }),
    }
}

/// Whether a cell's part is given its width as a number: its `width` prop, which a kit component sets on its root,
/// or its own `style`'s.
fn sized(node: Option<&Value>) -> bool {
    let Some(Value::Element(element)) = node else {
        return false;
    };
    let own = (element.props.get("style")).and_then(|style| style.get("width"));
    let prop = (element.props.get("width")).filter(|_| !element.is_html());
    if [own, prop]
        .into_iter()
        .any(|width| matches!(width, Some(Value::Number(_))))
    {
        return true;
    }
    // A story's own component is what it renders (`Agents`, a div of a default width).
    matches!(&element.kind, ElementKind::Local(Some(rendered)) if sized(Some(rendered)))
}

/// Whether a cell's part grows in its stage: its own `style` sets `flex` (`flex: 1`), as a part as wide as its cell's.
fn grows(node: Option<&Value>) -> bool {
    let Some(Value::Element(element)) = node else {
        return false;
    };
    let flex = element
        .props
        .get("style")
        .and_then(|style| style.get("flex"));
    match flex {
        Some(Value::Number(number)) => *number > 0.,
        Some(Value::String(text)) => text
            .split_whitespace()
            .next()
            .and_then(|grow| grow.parse::<f64>().ok())
            .is_some_and(|grow| grow > 0.),
        // Its root's own class grows it (`.form { flex: 1 }`), as the export's placing says.
        _ => element.placing.as_deref().is_some_and(|placing| {
            placing.split(';').any(|declaration| {
                let mut parts = declaration.splitn(2, ':');
                parts.next().map(str::trim) == Some("flex")
                    && parts
                        .next()
                        .and_then(|value| value.split_whitespace().next())
                        .and_then(|grow| grow.parse::<f64>().ok())
                        .is_some_and(|grow| grow > 0.)
            })
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{Size, least};

    /// Narrower than a column's least, a grid's one column is its least wide, past the grid's edge, but a thread's,
    /// whose least is no wider than the grid.
    #[test]
    fn a_column_s_least_is_its_size_s() {
        assert_eq!(least(Size::Compact, 868.), 150.);
        assert_eq!(least(Size::Wide, 300.), 320.);
        assert_eq!(least(Size::Thread, 868.), 660.);
        assert_eq!(least(Size::Thread, 300.), 300.);
    }
}
