//! The modules: the grid they sit in ([`ControlGrid`]), a module that opens out ([`ControlModule`]) and one with a
//! round switch ([`ControlToggle`]).

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme,
    control::{FOCUS_OFFSET, eased, eased_number_over, eased_over, focus_ring, shadows},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    motion::scaled,
    observe::Observe,
    primitives::{ClickHandler, Pressable, Provide, provided},
    theme::colour,
};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, IntoElement, ParentElement, Refineable,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    accesskit, canvas, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use super::{glance::Glance, remembered};

/// Where a part sits in a [`ControlGrid`]: the grid lines it runs between, across and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ControlPlace {
    /// Columns, from one line to another: `[1, 3]` is the first two.
    pub column: [i16; 2],
    /// Rows, likewise, in the grid's row unit. Without them, it takes the next row free.
    #[serde(default)]
    pub row: Option<[i16; 2]>,
}

/// How far a part runs where it isn't placed: across every column, or across two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Span {
    All,
    Two,
}

/// `part` where `place` puts it in its grid (`gridColumn`, `gridRow`), or across as far as its kind runs without one.
/// A part placed on rows tells its grid the last line it reaches, so the grid is that many rows tall.
pub(crate) fn placed<E: Styled>(part: E, place: Option<ControlPlace>, span: Span) -> E {
    match place {
        None => match span {
            Span::All => part.col_span_full(),
            Span::Two => part.col_span(2),
        },
        Some(place) => {
            let part = part.col_start(place.column[0]).col_end(place.column[1]);
            match place.row {
                None => part,
                Some([start, end]) => {
                    if let Some(rows) = provided::<GridRows>() {
                        rows.reach(end);
                    }
                    part.row_start(start).row_end(end)
                }
            }
        }
    }
}

/// The rows a grid's parts are placed on this frame: the last line any reaches.
#[derive(Default)]
struct GridRows {
    last_line: Cell<i16>,
}

impl GridRows {
    fn reach(&self, line: i16) {
        self.last_line.set(self.last_line.get().max(line));
    }

    fn rows(&self) -> u16 {
        u16::try_from(self.last_line.get() - 1).unwrap_or(0)
    }
}

/// What a story's JSON gives a grid.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlGridProps {
    /// How many columns across.
    pub columns: u16,
    /// How tall a row is, in px, for parts placed by rows: a round switch is two of 28, a large module six. Without
    /// it, each row is as tall as what is in it.
    pub row: Option<f32>,
}

impl Default for ControlGridProps {
    fn default() -> ControlGridProps {
        ControlGridProps {
            columns: 4,
            row: None,
        }
    }
}

/// The gap between a grid's modules, across and down.
const GAP: f32 = 10.;

/// The modules, in columns of equal width; each sits where its `place` says, a module across them all and a switch
/// across half without one.
#[derive(IntoElement)]
pub struct ControlGrid {
    id: ElementId,
    props: ControlGridProps,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ControlGrid {
    pub fn new(id: impl Into<ElementId>) -> ControlGrid {
        ControlGrid {
            id: id.into(),
            props: ControlGridProps::default(),
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: ControlGridProps) -> ControlGrid {
        self.props = props;
        self
    }

    pub fn columns(mut self, columns: u16) -> ControlGrid {
        self.props.columns = columns;
        self
    }

    pub fn row(mut self, row: f32) -> ControlGrid {
        self.props.row = Some(row);
        self
    }
}

impl ParentElement for ControlGrid {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlGrid {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlGrid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The rows its parts were placed on last frame, and those they are placed on this one: told again where they
        // differ, as a `ResizeObserver` tells a change after layout.
        let seen = window
            .use_keyed_state((self.id.clone(), "rows"), cx, |_, _| {
                Rc::new(Cell::new(0u16))
            })
            .read(cx)
            .clone();
        let now = Rc::new(GridRows::default());
        let mut grid = div().grid().grid_cols(self.props.columns).gap(px(GAP));
        if let Some(row) = self.props.row
            && seen.get() > 0
        {
            let rows = seen.get();
            grid = grid
                .grid_rows(rows)
                .h(px(f32::from(rows) * row + f32::from(rows - 1) * GAP));
        }
        grid.style().refine(&self.style);
        let told = now.clone();
        let grid = grid.children(self.children).child(
            canvas(
                move |_, window, _| {
                    let rows = told.rows();
                    if seen.replace(rows) != rows {
                        window.refresh();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0(),
        );
        Provide::new(now, grid)
    }
}

/// A module's sheet on the frosted panel (`.module`): a lighter sheet, its ring and lift, as `background` and
/// `box-shadow` have it.
pub(crate) fn sheet<E: Styled>(part: E, background: gpui_kit::Hsla, cx: &App) -> E {
    let theme = cx.theme().tokens;
    let mut lift = shadows(theme.frost_ring);
    lift.extend(shadows(theme.lift));
    part.min_w(px(0.))
        .min_h(px(0.))
        .rounded(px(15.))
        .bg(background)
        .shadow(lift)
        .text_color(colour(theme.t_1))
        .text_left()
}

/// What a module pressed like a button does as it eases: its sheet whiter under the pointer over `--fast`, and drawn
/// at 0.985 while held, over `--base` on `--ease-fold`.
pub(crate) fn module_look(
    id: &ElementId,
    hovered: bool,
    held: bool,
    window: &mut Window,
    cx: &mut App,
) -> (gpui_kit::Hsla, f32) {
    let theme = cx.theme().tokens;
    let background = eased(
        (id.clone(), "background"),
        colour(if hovered {
            theme.frost_hover
        } else {
            theme.frost_sheet
        }),
        window,
        cx,
    );
    let scale = eased_number_over(
        (id.clone(), "press"),
        if held { 0.985 } else { 1. },
        tokens::BASE,
        tokens::EASE_FOLD,
        window,
        cx,
    );
    (background, scale)
}

/// Where a module's content box crosses `@container (max-width: 140px)`.
const NARROW: f32 = 140.;

/// A module's width as it was last laid out, and a canvas that keeps it, refreshing where it crosses `NARROW`.
fn measured(id: &ElementId, window: &mut Window, cx: &mut App) -> (Option<f32>, AnyElement) {
    let width = window
        .use_keyed_state((id.clone(), "width"), cx, |_, _| {
            Rc::new(Cell::new(None::<f32>))
        })
        .read(cx)
        .clone();
    let was = width.get();
    let keeper = canvas(
        move |bounds, window, _| {
            let now = f32::from(bounds.size.width);
            if width.replace(Some(now)) != Some(now) {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element();
    (was, keeper)
}

/// One module: a glance at where something stands, which opens out when pressed. Narrow, as a tall module in a column
/// of its own, its title wraps and its chevron gives way. Its name is its title, its aside and what its glances say,
/// as a button is named by its words.
#[derive(IntoElement)]
pub struct ControlModule {
    id: ElementId,
    title: SharedString,
    aside: Option<SharedString>,
    place: Option<ControlPlace>,
    on_click: Option<ClickHandler>,
    children: Vec<AnyElement>,
    words: Vec<SharedString>,
    forced: Forced,
    style: StyleRefinement,
}

impl ControlModule {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> ControlModule {
        ControlModule {
            id: id.into(),
            title: title.into(),
            aside: None,
            place: None,
            on_click: None,
            children: Vec::new(),
            words: Vec::new(),
            forced: forced::take(Kind::new("button")),
            style: StyleRefinement::default(),
        }
    }

    /// A word beside the title: 7 accounts.
    pub fn aside(mut self, aside: impl Into<SharedString>) -> ControlModule {
        self.aside = Some(aside.into());
        self
    }

    /// Where it sits in the grid. Without it, across every column.
    pub fn place(mut self, place: ControlPlace) -> ControlModule {
        self.place = Some(place);
        self
    }

    /// Opens it out.
    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlModule {
        self.on_click = Some(Rc::new(on));
        self
    }

    /// What it says at a glance, spread down its height: a [`super::ControlAgents`], a [`super::ControlMarks`] and a
    /// [`super::ControlLine`]. Its words become part of the module's name.
    pub fn glance(mut self, glance: impl Glance) -> ControlModule {
        self.words.push(glance.words());
        self.children.push(glance.into_any_element());
        self
    }

    /// The words of what it holds that isn't a [`Glance`], for its name: GPUI names a part by its label alone.
    pub fn says(mut self, words: impl Into<SharedString>) -> ControlModule {
        self.words.push(words.into());
        self
    }
}

impl ParentElement for ControlModule {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlModule {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Words joined as a name from content joins its parts: by a space, the empty left out.
pub(crate) fn joined<'a>(words: impl IntoIterator<Item = &'a SharedString>) -> SharedString {
    words
        .into_iter()
        .map(|words| words.trim())
        .filter(|words| !words.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .into()
}

impl RenderOnce for ControlModule {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let theme = cx.theme().tokens;
        let (focus, mark) = remembered(&id, &self.title, window, cx);
        let name = joined(
            std::iter::once(&self.title)
                .chain(self.aside.as_ref())
                .chain(self.words.iter()),
        );
        let on_click = self.on_click.clone();
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(
                move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                    mark();
                    if let Some(on) = &on_click {
                        on(event, window, cx);
                    }
                },
            )),
            focus: Some(focus),
            ..Pressable::new(id.clone(), name, self.forced)
        }
        .build(window, cx);
        let (background, scale) = module_look(&id, pointer.hovered, pointer.held, window, cx);
        // `.opens`: an inline-size container; its sides come in to 12% of its width where that is less than 14px.
        let (width, keeper) = measured(&id, window, cx);
        let inline = width.map_or(14., |width| (width * 0.12).min(14.));
        let narrow = width.is_some_and(|width| width - 2. * inline <= NARROW);
        let mut module = placed(
            sheet(root.relative().flex().flex_col(), background, cx),
            self.place,
            Span::All,
        )
        .justify_between()
        .gap(px(10.))
        .pt(px(12.))
        .pb(px(13.))
        .px(px(inline));
        module.style().refine(&self.style);
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_color(colour(theme.t_3))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour(theme.t_2))
                    .map(|title| match narrow {
                        true => title
                            .text_size(px(11.5))
                            .line_height(gpui_kit::relative(1.3)),
                        false => title.text_size(px(12.)),
                    })
                    .child(self.title),
            )
            .when_some(self.aside, |head, aside| {
                head.child(div().text_size(px(11.5)).whitespace_nowrap().child(aside))
            })
            .when(!narrow, |head| {
                head.child(Icon::new(IconName::Chevron).size(11.).opacity(0.7))
            });
        let module = module
            .child(keeper)
            .child(head)
            .children(self.children)
            .when(pointer.focus_visible, |module| {
                module.child(focus_ring(15., FOCUS_OFFSET, cx))
            })
            .observe();
        // Narrow, what it says runs on: a line wraps rather than cuts.
        Provide::new(Rc::new(Narrow(narrow)), scaled(module, scale))
    }
}

/// Whether the module a part sits in is narrow (`@container (max-width: 140px)`): a line in it runs on.
pub(crate) struct Narrow(pub bool);

/// What a story's JSON gives a toggle, beside its glyph and handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlToggleProps {
    pub title: SharedString,
    /// Where it stands, under the title: While work runs.
    pub line: Option<SharedString>,
    pub on: bool,
    /// Where it sits in the grid. Without it, across two columns.
    pub place: Option<ControlPlace>,
}

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(&mut Window, &mut App)>;

/// A module with a round switch: the circle turns it on or off; the name opens it out.
#[derive(IntoElement)]
pub struct ControlToggle {
    id: ElementId,
    props: ControlToggleProps,
    glyph: Option<AnyElement>,
    on_change: Option<OnChange>,
    on_open: Option<OnOpen>,
    circle_forced: Forced,
    words_forced: Forced,
    style: StyleRefinement,
}

impl ControlToggle {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        on: bool,
    ) -> ControlToggle {
        let props = ControlToggleProps {
            title: title.into(),
            on,
            ..ControlToggleProps::default()
        };
        ControlToggle::from_props(id, props)
    }

    pub fn from_props(id: impl Into<ElementId>, props: ControlToggleProps) -> ControlToggle {
        ControlToggle {
            id: id.into(),
            circle_forced: forced::take(
                Kind::new("button")
                    .role("switch")
                    .attr("aria-label", &props.title),
            ),
            words_forced: forced::take(Kind::new("button")),
            props,
            glyph: None,
            on_change: None,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn line(mut self, line: impl Into<SharedString>) -> ControlToggle {
        self.props.line = Some(line.into());
        self
    }

    pub fn place(mut self, place: ControlPlace) -> ControlToggle {
        self.props.place = Some(place);
        self
    }

    /// What the round switch shows.
    pub fn glyph(mut self, glyph: impl IntoElement) -> ControlToggle {
        self.glyph = Some(glyph.into_any_element());
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ControlToggle {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Opens it out, for the rest of its settings. Without it, the name is only text.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ControlToggle {
        self.on_open = Some(Rc::new(on));
        self
    }
}

impl Styled for ControlToggle {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlToggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let props = self.props;
        let theme = cx.theme().tokens;
        let on = props.on;

        // The round switch.
        let circle_id: ElementId = (id.clone(), "circle").into();
        let on_change = self.on_change.clone();
        let (circle, pointer) = Pressable {
            on_click: Some(Rc::new(
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    if let Some(on_change) = &on_change {
                        on_change(!on, window, cx);
                    }
                },
            )),
            ..Pressable::new(circle_id.clone(), props.title.clone(), self.circle_forced)
        }
        .build(window, cx);
        let (fill, ink) = match (on, pointer.hovered) {
            (true, _) => (theme.ink_fill, theme.on_ink),
            (false, true) => (theme.frost_well_hover, theme.t_2),
            (false, false) => (theme.frost_well, theme.t_2),
        };
        let fill = eased_over(
            (circle_id.clone(), "background"),
            colour(fill),
            tokens::BASE,
            tokens::EASE,
            window,
            cx,
        );
        let ink = eased_over(
            (circle_id.clone(), "color"),
            colour(ink),
            tokens::BASE,
            tokens::EASE,
            window,
            cx,
        );
        let scale = eased_number_over(
            (circle_id.clone(), "press"),
            if pointer.held { 0.92 } else { 1. },
            tokens::BASE,
            tokens::EASE_FOLD,
            window,
            cx,
        );
        let circle = circle
            .role(Role::Switch)
            .aria_toggled(if on {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            })
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(38.))
            .rounded(px(99.))
            .bg(fill)
            .text_color(ink)
            .children(self.glyph)
            .when(pointer.focus_visible, |circle| {
                circle.child(focus_ring(99., FOCUS_OFFSET, cx))
            })
            .observe();

        // Its words: a button that opens it out, or only text.
        let words = match self.on_open {
            Some(on_open) => {
                let words_id: ElementId = (id.clone(), "words").into();
                // Back from its detail: focus returns to its words, as to a module.
                let (focus, mark) = remembered(&words_id, &props.title, window, cx);
                let name = joined(std::iter::once(&props.title).chain(props.line.as_ref()));
                let (button, pointer) = Pressable {
                    on_click: Some(Rc::new(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            mark();
                            on_open(window, cx);
                        },
                    )),
                    focus: Some(focus),
                    ..Pressable::new(words_id, name, self.words_forced)
                }
                .build(window, cx);
                toggle_words(button.relative(), &props, cx)
                    .when(pointer.focus_visible, |button| {
                        button.child(focus_ring(0., FOCUS_OFFSET, cx))
                    })
                    .observe()
                    .into_any_element()
            }
            None => toggle_words(div(), &props, cx).into_any_element(),
        };

        let mut toggle = placed(
            sheet(div().relative().flex(), colour(theme.frost_sheet), cx),
            props.place,
            Span::Two,
        )
        .items_center()
        .gap(px(11.))
        .min_h(px(66.))
        .pl(px(12.))
        .pr(px(10.));
        toggle.style().refine(&self.style);
        toggle.child(scaled(circle, scale)).child(words)
    }
}

/// A toggle's words (`.toggleWords`): its title, and where it stands under it, cut short where it runs out of room.
fn toggle_words<E: Styled + ParentElement + gpui_kit::prelude::FluentBuilder>(
    part: E,
    props: &ControlToggleProps,
    cx: &App,
) -> E {
    let theme = cx.theme().tokens;
    part.flex_1()
        .min_w(px(0.))
        .self_stretch()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(1.))
        .text_left()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colour(theme.t_1))
                .child(props.title.clone()),
        )
        .when_some(props.line.clone(), |part, line| {
            part.child(
                div()
                    .text_size(px(11.5))
                    .text_color(colour(theme.t_3))
                    .truncate()
                    .child(line),
            )
        })
}
