//! `setup/ControlCenter`: settings as a panel of modules that opens from where the person asked for it, as a
//! system's control centre does: each module says how a setting stands at a glance and opens its own page in the
//! panel ([`ControlDetail`]), a switch turns over where it is ([`ControlToggle`]), and what is rarely needed is a row
//! of links at its foot ([`ControlLink`]).
//!
//! The panel grows and shrinks to what it holds (`Fit`): on the web its height eases from one to the next, which the
//! engine doesn't draw (a transition of a size); here it is what it holds at once, to the whole pixel. Its width is
//! eased as the web's is.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{BrandChip, Icon, IconName, brands::Brand},
    observe::ObservePart as _,
    primitives::{
        Align, EscapeKey, Heading, HeadingLevel, IconButton, IconButtonSize, InitialFocus, Popover,
        Pressable, Presses, Provide, VisuallyHidden, provided,
    },
};
use althar_tokens as tokens;
use althar_words::{types::ControlLineText, words};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Element, ElementId, Entity, GlobalElementId,
    InspectorElementId, InteractiveElement as _, IntoElement, LayoutId, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window,
    base::{Transition, transition},
    canvas, div,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use crate::settings_nav::NavFocuses;

static STYLES: Module = Module::new("setup/ControlCenter/ControlCenter.module.css");

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

type Press = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Turned = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The module, picture or link last pressed, so it takes the focus back when the person steps back to all of them.
#[derive(Default)]
pub(crate) struct Opening {
    last: RefCell<Option<SharedString>>,
}

impl Opening {
    pub(crate) fn mark(&self, title: &SharedString) {
        *self.last.borrow_mut() = Some(title.clone());
    }

    pub(crate) fn take(&self, title: &SharedString) -> bool {
        let mut last = self.last.borrow_mut();
        if last.as_ref() != Some(title) {
            return false;
        }
        *last = None;
        true
    }
}

/// The [`Opening`] a component keeps, to provide round what is pressed to open something in its place.
pub(crate) fn opening(id: &ElementId, window: &mut Window, cx: &mut App) -> Rc<Opening> {
    window
        .use_keyed_state((id.clone(), "opened"), cx, |_, _| {
            Rc::new(Opening::default())
        })
        .read(cx)
        .clone()
}

/// Focus to `focus` where it went with what was open (the web's `focusLost`): at once where nothing has it, and
/// otherwise once this frame is drawn, where what has it wasn't drawn in it. What was pressed to get here still has
/// the focus while the frame that leaves it out is made.
pub(crate) fn focus_where_lost(focus: &gpui_kit::FocusHandle, window: &mut Window, cx: &mut App) {
    if window.focused(cx).is_none() {
        althar_kit::dom::focus_in_view(focus, window, cx);
        return;
    }
    let focus = focus.clone();
    window.on_next_frame(move |window, cx| {
        if window
            .focused(cx)
            .is_none_or(|focused| !focused.is_rendered(window))
        {
            althar_kit::dom::focus_in_view(&focus, window, cx);
        }
    });
}

/// What opens a page remembers that it did ([`Opening::mark`]), and has the focus again as it comes back, when the
/// person steps back to all of them and focus went with what was open.
fn remembered(
    id: &ElementId,
    title: &SharedString,
    on_click: Option<Press>,
    window: &mut Window,
    cx: &mut App,
) -> (gpui_kit::FocusHandle, Option<Press>) {
    let opened = provided::<Opening>();
    // In a nav whose sections are each a page of their own, what is pressed goes with its page: the next page's has it.
    let focus = match provided::<NavFocuses>() {
        Some(focuses) => focuses.of(&format!("open {title}").into(), cx),
        None => focus_handle(id, window, cx),
    };
    if let Some(opened) = &opened
        && opened.take(title)
    {
        focus_where_lost(&focus, window, cx);
    }
    let title = title.clone();
    let press = on_click.map(|on_click| -> Press {
        Rc::new(move |event, window, cx| {
            if let Some(opened) = &opened {
                opened.mark(&title);
            }
            on_click(event, window, cx);
        })
    });
    (focus, press)
}

/// The panel: a popover from what was pressed, as wide as it is told, holding the modules or a module's page.
#[derive(IntoElement)]
pub struct ControlCenter {
    id: ElementId,
    popover: Popover,
    width: f32,
    children: Vec<AnyElement>,
}

/// `value` as `.panel`'s and `.fit`'s `transition: … var(--fold) var(--ease-fold)` draw it: eased to from what it
/// was, and at once the first time and with less motion.
fn folded(id: ElementId, value: f32, window: &mut Window, cx: &mut App) -> f32 {
    if cx.reduce_motion() {
        return value;
    }
    let policy = Transition::new(tokens::FOLD).ease(|progress| tokens::EASE_FOLD.sample(progress));
    transition(id, value, policy, window, cx)
}

impl ControlCenter {
    pub fn new(id: impl Into<ElementId>, trigger: impl Presses) -> ControlCenter {
        let id = id.into();
        ControlCenter {
            popover: Popover::new(id.clone(), trigger, words().kit.setup.control_center.label)
                .align(Align::End)
                .width(440.)
                .padded(false)
                .initial_focus(InitialFocus::Panel),
            id,
            width: 440.,
            children: Vec::new(),
        }
    }

    /// Its panel's name for a screen reader, in place of "Settings".
    pub fn label(mut self, label: impl Into<SharedString>) -> ControlCenter {
        self.popover = self.popover.label(label);
        self
    }

    pub fn width(mut self, width: f32) -> ControlCenter {
        self.width = width;
        self
    }

    pub fn open(mut self, open: bool) -> ControlCenter {
        self.popover = self.popover.open(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> ControlCenter {
        self.popover = self.popover.default_open(open);
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ControlCenter {
        self.popover = self.popover.on_open_change(on);
        self
    }

    /// Whether focus goes back to what opened it as it closes: not where it was left for a dialog, which has it.
    pub fn return_focus(mut self, returns: impl Fn(&App) -> bool + 'static) -> ControlCenter {
        self.popover = self.popover.return_focus(returns);
        self
    }

    /// Something in it is under way: a press outside doesn't close it. Escape still does, through
    /// [`ControlCenter::on_escape_key_down`].
    pub fn holding(mut self, holding: bool) -> ControlCenter {
        if holding {
            self.popover = self
                .popover
                .on_interact_outside(|outside, _, _| outside.prevent_default());
        }
        self
    }

    /// Escape, before it closes: prevent the default to step back out of an opened module instead.
    pub fn on_escape_key_down(
        mut self,
        on: impl Fn(&mut EscapeKey, &mut Window, &mut App) + 'static,
    ) -> ControlCenter {
        self.popover = self.popover.on_escape_key_down(on);
        self
    }
}

impl ParentElement for ControlCenter {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ControlCenter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let opened = opening(&self.id, window, cx);
        // `Fit`: the panel is as tall as what is open, to the whole pixel (`offsetHeight`). The first measure is
        // taken up in the frame after; a change one frame later again, as the web's observer hands it to the next
        // render.
        let (height, shown) = window
            .use_keyed_state((self.id.clone(), "fit"), cx, |_, _| {
                (
                    Rc::new(Cell::new(None::<f32>)),
                    Rc::new(Cell::new(None::<f32>)),
                )
            })
            .read(cx)
            .clone();
        let measured = height.clone();
        let mut inner = el(&STYLES, "inner")
            .on(div().id(sub(&self.id, "inner")))
            .finish(move |host| {
                gpui_kit::IntoElement::into_any_element(Measured {
                    child: gpui_kit::IntoElement::into_any_element(host),
                    height: measured,
                })
            });
        for child in self.children {
            inner = inner.element(child);
        }
        let width = folded(sub(&self.id, "width"), self.width, window, cx);
        let latest = height.get().map(f32::round);
        let height = match shown.get() {
            Some(was) if latest != Some(was) => {
                window.request_animation_frame();
                Some(was)
            }
            _ => latest,
        };
        shown.set(latest);
        // The width of the frame before this one, which its place is still for.
        let frames = window
            .use_keyed_state((self.id.clone(), "placed"), cx, |_, _| {
                Rc::new(Cell::new(None::<(Instant, f32, f32)>))
            })
            .read(cx)
            .clone();
        let now = cx.background_executor().now();
        let before = match frames.get() {
            Some((at, _, before)) if at == now => before,
            Some((_, drawn, _)) => drawn,
            None => width,
        };
        frames.set(Some((now, width, before)));
        // `.panel`'s own `open`: from a point 24px in from its right edge, 6px above its place.
        let popover = self
            .popover
            .width(self.width)
            .drawn_width(width, before)
            .entrance(24., -6.);
        el(&STYLES, "panel")
            .holding()
            .styling(popover.child(Provide::new(opened, {
                // Named as the web's motion names it, by its class: its height glides to what the panel holds.
                let mut fit = el(&STYLES, "fit")
                    .on(div().id(sub(&self.id, "fit-box")))
                    .finish(|fit| fit.part("fit").into_any_element());
                if let Some(height) = height {
                    fit = fit.style("height", format!("{height}px"));
                }
                fit.child(inner)
            })))
    }
}

/// What `Fit` measures: the inner's box, kept as it is laid out, asking for another frame when it changes.
struct Measured {
    child: AnyElement,
    height: Rc<Cell<Option<f32>>>,
}

impl Element for Measured {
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
        (self.child.request_layout(window, cx), ())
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
        let height = f32::from(bounds.size.height);
        if self
            .height
            .replace(Some(height))
            .is_none_or(|was| (was - height).abs() > 0.01)
        {
            window.request_animation_frame();
        }
        self.child.prepaint(window, cx);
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
        self.child.paint(window, cx);
    }
}

/// Where a module sits on the grid: its columns, and its rows where it is taller than one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ControlPlace {
    pub column: (u32, u32),
    #[serde(default)]
    pub row: Option<(u32, u32)>,
}

/// `el`, placed.
fn placed(part: El, place: Option<ControlPlace>) -> El {
    let Some(place) = place else { return part };
    let part = part.style(
        "grid-column",
        format!("{} / {}", place.column.0, place.column.1),
    );
    match place.row {
        Some(row) => part.style("grid-row", format!("{} / {}", row.0, row.1)),
        None => part,
    }
}

/// The modules' grid.
#[derive(IntoElement)]
pub struct ControlGrid {
    columns: u32,
    row: Option<f32>,
    children: Vec<AnyElement>,
    /// Classes a consumer's module gives it, as a `className` does.
    classes: Vec<(&'static Module, &'static str)>,
    /// What it holds, for a screen reader: it is then a group by that name (`role="group"`, `aria-label`).
    label: Option<(ElementId, SharedString)>,
}

impl ControlGrid {
    pub fn new() -> ControlGrid {
        ControlGrid {
            columns: 4,
            row: None,
            children: Vec::new(),
            classes: Vec::new(),
            label: None,
        }
    }

    pub fn columns(mut self, columns: u32) -> ControlGrid {
        self.columns = columns;
        self
    }

    /// A row's height, where it isn't the grid's own.
    pub fn row(mut self, row: f32) -> ControlGrid {
        self.row = Some(row);
        self
    }

    /// Adds a class of the consumer's module, as `className={s.grid}` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> ControlGrid {
        self.classes.push((module, class));
        self
    }

    /// Names what it holds: a group by that name, as the web's `role="group"` and `aria-label` on it.
    pub fn group(
        mut self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> ControlGrid {
        self.label = Some((id.into(), label.into()));
        self
    }
}

impl Default for ControlGrid {
    fn default() -> ControlGrid {
        ControlGrid::new()
    }
}

impl ParentElement for ControlGrid {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ControlGrid {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut grid = el(&STYLES, "grid").style("--columns", self.columns.to_string());
        for (module, class) in self.classes {
            grid = grid.class(module, class);
        }
        if let Some((id, label)) = self.label {
            grid = grid
                .attr("role", "group")
                .on(gpui_kit::InteractiveElement::id(gpui_kit::div(), id)
                    .role(Role::Group)
                    .aria_label(label))
                .observed();
        }
        if let Some(row) = self.row {
            grid = grid.style("--row", format!("{row}px"));
        }
        for child in self.children {
            grid = grid.element(child);
        }
        grid
    }
}

/// A module that opens its page: its title, how it stands beside it, and what it shows at a glance.
#[derive(IntoElement)]
pub struct ControlModule {
    id: ElementId,
    title: SharedString,
    /// Its name, where what it holds says more than its title.
    name: Option<SharedString>,
    aside: Option<AnyElement>,
    place: Option<ControlPlace>,
    on_click: Option<Press>,
    children: Vec<AnyElement>,
}

impl ControlModule {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> ControlModule {
        ControlModule {
            id: id.into(),
            title: title.into(),
            name: None,
            aside: None,
            place: None,
            on_click: None,
            children: Vec::new(),
        }
    }

    /// Its name as the web's is: its title and the words of what it holds.
    pub fn name(mut self, name: impl Into<SharedString>) -> ControlModule {
        self.name = Some(name.into());
        self
    }

    pub fn aside(mut self, aside: impl IntoElement) -> ControlModule {
        self.aside = Some(aside.into_any_element());
        self
    }

    pub fn place(mut self, place: Option<ControlPlace>) -> ControlModule {
        self.place = place;
        self
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlModule {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl ParentElement for ControlModule {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ControlModule {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, on_click) = remembered(&self.id, &self.title, self.on_click, window, cx);
        let (root, pointer) = Pressable {
            on_click,
            focus: Some(focus),
            ..Pressable::new(
                self.id.clone(),
                self.name.unwrap_or_else(|| self.title.clone()),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        // `.opens`' `padding-inline: min(14px, 12%)`, which the engine doesn't hold to its least: a module one column
        // wide is narrower than 117px, so its sides are the 12%.
        let narrow = self
            .place
            .is_some_and(|place| place.column.1 == place.column.0 + 1);
        let mut module = placed(el(&STYLES, "module opens").tag("button"), self.place)
            .when(narrow, |module| module.style("padding-inline", "12%"))
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .observed()
            .child(
                el(&STYLES, "head")
                    .tag("span")
                    .child(el(&STYLES, "title").tag("span").text(self.title))
                    .when_some(self.aside, |head, aside| {
                        head.child(el(&STYLES, "aside").tag("span").element(aside))
                    })
                    .child(
                        el(&STYLES, "chevron")
                            .tag("svg")
                            .styling(Icon::new(IconName::Chevron).size(11.)),
                    ),
            );
        for child in self.children {
            module = module.element(child);
        }
        module
    }
}

/// A setting that turns over where it is: a round switch, and its words, which open its page where it has one.
#[derive(IntoElement)]
pub struct ControlToggle {
    id: ElementId,
    title: SharedString,
    line: Option<AnyElement>,
    /// Its words' name where they open its page, as the web's is: its title and its line's words.
    opens_name: Option<SharedString>,
    on: bool,
    glyph: AnyElement,
    place: Option<ControlPlace>,
    on_change: Option<Turned>,
    on_open: Option<Press>,
    /// Classes a consumer's module gives it, as a `className` does.
    classes: Vec<(&'static Module, &'static str)>,
    /// Whether its title, cut short with …, shows whole as the pointer rests on it.
    titled_when_cut: bool,
}

impl ControlToggle {
    pub fn titled_when_cut(mut self) -> ControlToggle {
        self.titled_when_cut = true;
        self
    }

    /// Adds a class of the consumer's module, as `className={s.tile}` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> ControlToggle {
        self.classes.push((module, class));
        self
    }

    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        on: bool,
        glyph: impl IntoElement,
    ) -> ControlToggle {
        ControlToggle {
            id: id.into(),
            title: title.into(),
            line: None,
            opens_name: None,
            on,
            glyph: glyph.into_any_element(),
            place: None,
            on_change: None,
            on_open: None,
            classes: Vec::new(),
            titled_when_cut: false,
        }
    }

    pub fn line(mut self, line: impl IntoElement) -> ControlToggle {
        self.line = Some(line.into_any_element());
        self
    }

    pub fn opens_name(mut self, name: impl Into<SharedString>) -> ControlToggle {
        self.opens_name = Some(name.into());
        self
    }

    pub fn place(mut self, place: Option<ControlPlace>) -> ControlToggle {
        self.place = place;
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ControlToggle {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_open(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlToggle {
        self.on_open = Some(Rc::new(on));
        self
    }
}

/// Says in `cut` whether `words`, set as they are where this stands, are wider than it.
fn measures_cut(words: SharedString, cut: Entity<bool>) -> AnyElement {
    canvas(
        move |bounds, window, cx| {
            let style = window.text_style();
            let size = style.font_size.to_pixels(window.rem_size());
            let line = window.text_system().shape_line(
                words.clone(),
                size,
                &[style.to_run(words.len())],
                None,
            );
            let now = line.width > bounds.size.width + px(1.);
            if *cut.read(cx) != now {
                cut.update(cx, |cut, _| *cut = now);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

impl RenderOnce for ControlToggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let on = self.on;
        let circle_id = sub(&id, "circle");
        let on_change = self.on_change;
        let (root, pointer) = Pressable {
            on_click: on_change.map(|on_change| -> Press {
                Rc::new(move |_, window, cx| on_change(!on, window, cx))
            }),
            ..Pressable::new(
                circle_id.clone(),
                self.title.clone(),
                forced::take(
                    Kind::new("button")
                        .role("switch")
                        .attr("aria-label", &self.title),
                ),
            )
        }
        .build(window, cx);
        let circle = el(&STYLES, if on { "circle circleOn" } else { "circle" })
            .tag("button")
            .attr("role", "switch")
            .attr("aria-checked", if on { "true" } else { "false" })
            .id(circle_id)
            .pointer(pointer)
            .on(root.role(Role::Switch).aria_toggled(if on {
                gpui_kit::accesskit::Toggled::True
            } else {
                gpui_kit::accesskit::Toggled::False
            }))
            .observed()
            .element(self.glyph);
        // Cut short as last drawn, its title says it whole.
        let cut = self
            .titled_when_cut
            .then(|| window.use_keyed_state(sub(&id, "cut"), cx, |_, _| false));
        let mut title = el(&STYLES, "toggleTitle")
            .tag("span")
            .text(self.title.clone());
        if let Some(cut) = cut {
            if *cut.read(cx) {
                title = title.attr("title", self.title.clone());
            }
            title = title
                .style("position", "relative")
                .element(measures_cut(self.title.clone(), cut));
        }
        let words = |part: El| {
            part.child(title).when_some(self.line, |part, line| {
                part.child(el(&STYLES, "toggleLine").tag("span").element(line))
            })
        };
        let words = match self.on_open {
            None => words(el(&STYLES, "toggleWords").tag("span")),
            Some(on_open) => {
                let words_id = sub(&id, "words");
                let (focus, on_click) =
                    remembered(&words_id, &self.title, Some(on_open), window, cx);
                let (root, pointer) = Pressable {
                    on_click,
                    focus: Some(focus),
                    ..Pressable::new(
                        words_id.clone(),
                        self.opens_name.unwrap_or_else(|| self.title.clone()),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                words(
                    el(&STYLES, "toggleWords")
                        .tag("button")
                        .id(words_id)
                        .pointer(pointer)
                        .on(root)
                        .observed(),
                )
            }
        };
        let module = self.classes.into_iter().fold(
            el(&STYLES, "module half toggle"),
            |module, (sheet, class)| module.class(sheet, class),
        );
        placed(module, self.place).child(circle).child(words)
    }
}

/// How a line of a module reads: quiet, or the person's to see to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ControlTone {
    #[default]
    Quiet,
    Yours,
}

/// A line of a module; `Yours` where something there waits on the person, with a dot before it.
#[derive(IntoElement)]
pub struct ControlLine {
    tone: Option<ControlTone>,
    /// Its words, set in its own line: they wrap or are cut as the line's style says.
    words: Option<SharedString>,
    children: Vec<AnyElement>,
    text: ControlLineText,
}

impl ControlLine {
    pub fn new(tone: Option<ControlTone>) -> ControlLine {
        ControlLine {
            tone,
            words: None,
            children: Vec::new(),
            text: words().kit.setup.control_line,
        }
    }

    /// Its own words, where a consumer says them its own way.
    pub fn text(mut self, text: ControlLineText) -> ControlLine {
        self.text = text;
        self
    }

    pub fn words(mut self, words: impl Into<SharedString>) -> ControlLine {
        self.words = Some(words.into());
        self
    }
}

impl ParentElement for ControlLine {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ControlLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let yours = self.tone == Some(ControlTone::Yours);
        let mut line = el(&STYLES, if yours { "line yoursLine" } else { "line" }).tag("span");
        if yours {
            line = line.child(el(&STYLES, "dot").tag("span"));
        }
        if let Some(words) = self.words {
            line = line.text(words);
        }
        for child in self.children {
            line = line.inline(child);
        }
        if yours {
            line = line.element(VisuallyHidden::new(format!(", {}", self.text.yours)));
        }
        line
    }
}

impl ControlLine {
    /// What a line says to a screen reader, as part of its module's name: its words, and what a yours line adds.
    pub fn said(tone: Option<ControlTone>, words_said: &str) -> String {
        match tone {
            Some(ControlTone::Yours) => {
                format!("{words_said} , {}", words().kit.setup.control_line.yours)
            }
            _ => words_said.to_owned(),
        }
    }
}

/// An agent, as a module shows it at a glance.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AgentGlance {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    pub line: SharedString,
    #[serde(default)]
    pub tone: Option<ControlTone>,
}

impl AgentGlance {
    /// What it says in its module's name.
    pub fn said(&self) -> String {
        format!("{} {}", self.name, ControlLine::said(self.tone, &self.line))
    }
}

/// The agents, each by its mark, its name and how it stands.
#[derive(IntoElement)]
pub struct ControlAgents {
    agents: Vec<AgentGlance>,
    text: ControlLineText,
}

impl ControlAgents {
    pub fn new(agents: Vec<AgentGlance>) -> ControlAgents {
        ControlAgents {
            agents,
            text: words().kit.setup.control_line,
        }
    }

    /// Its lines' words, where a consumer says them its own way.
    pub fn text(mut self, text: ControlLineText) -> ControlAgents {
        self.text = text;
        self
    }
}

/// A brand's chip, flat on a module.
fn chip(brand: Option<Brand>, size: f32) -> El {
    el(&STYLES, "flatChip").styling(BrandChip::new(brand).size(size))
}

impl RenderOnce for ControlAgents {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = self.text;
        el(&STYLES, "agents")
            .tag("span")
            .children(self.agents.into_iter().map(move |agent| {
                el(&STYLES, "agent")
                    .tag("span")
                    .child(chip(agent.brand, 30.))
                    .child(
                        el(&STYLES, "agentWords")
                            .tag("span")
                            .child(el(&STYLES, "agentName").tag("span").text(agent.name))
                            .element(ControlLine::new(agent.tone).words(agent.line).text(text)),
                    )
            }))
    }
}

/// A mark, as a module shows several at a glance.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MarkGlance {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    #[serde(default)]
    pub faint: bool,
    #[serde(default)]
    pub yours: bool,
}

impl MarkGlance {
    /// What it says in its module's name.
    pub fn said(&self) -> String {
        if self.yours {
            format!("{}, {}", self.name, words().kit.setup.control_line.yours)
        } else {
            self.name.to_string()
        }
    }
}

/// Marks in a row, each named for whoever can't see it.
#[derive(IntoElement)]
pub struct ControlMarks {
    marks: Vec<MarkGlance>,
}

impl ControlMarks {
    pub fn new(marks: Vec<MarkGlance>) -> ControlMarks {
        ControlMarks { marks }
    }
}

impl RenderOnce for ControlMarks {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "marks")
            .tag("span")
            .children(self.marks.into_iter().map(|mark| {
                el(&STYLES, if mark.faint { "mark faint" } else { "mark" })
                    .tag("span")
                    .child(chip(mark.brand, 24.))
                    .element(VisuallyHidden::new(mark.said()))
                    .when(mark.yours, |part| {
                        part.child(el(&STYLES, "markDot").tag("span"))
                    })
            }))
    }
}

/// A module's words beside a mark: a title and a line.
#[derive(IntoElement)]
pub struct ControlWords {
    title: AnyElement,
    line: Option<AnyElement>,
    brand: Option<Brand>,
    mark: Option<AnyElement>,
}

impl ControlWords {
    pub fn new(title: impl IntoElement) -> ControlWords {
        ControlWords {
            title: title.into_any_element(),
            line: None,
            brand: None,
            mark: None,
        }
    }

    pub fn line(mut self, line: impl IntoElement) -> ControlWords {
        self.line = Some(line.into_any_element());
        self
    }

    pub fn brand(mut self, brand: Option<Brand>) -> ControlWords {
        self.brand = brand;
        self
    }

    pub fn mark(mut self, mark: impl IntoElement) -> ControlWords {
        self.mark = Some(mark.into_any_element());
        self
    }
}

impl RenderOnce for ControlWords {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "words")
            .tag("span")
            .when_some(self.brand, |part, brand| part.child(chip(Some(brand), 30.)))
            .when_some(self.mark, |part, mark| part.element(mark))
            .child(
                el(&STYLES, "agentWords")
                    .tag("span")
                    .child(el(&STYLES, "wordsTitle").tag("span").element(self.title))
                    .when_some(self.line, |part, line| {
                        part.child(el(&STYLES, "wordsLine").tag("span").element(line))
                    }),
            )
    }
}

/// A module that is a picture of what it sets, with its title and what is chosen under it.
#[derive(IntoElement)]
pub struct ControlPicture {
    id: ElementId,
    title: SharedString,
    name: SharedString,
    picture: AnyElement,
    place: Option<ControlPlace>,
    on_click: Option<Press>,
}

impl ControlPicture {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        name: impl Into<SharedString>,
        picture: impl IntoElement,
    ) -> ControlPicture {
        ControlPicture {
            id: id.into(),
            title: title.into(),
            name: name.into(),
            picture: picture.into_any_element(),
            place: None,
            on_click: None,
        }
    }

    pub fn place(mut self, place: Option<ControlPlace>) -> ControlPicture {
        self.place = place;
        self
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlPicture {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ControlPicture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, on_click) = remembered(&self.id, &self.title, self.on_click, window, cx);
        let (root, pointer) = Pressable {
            on_click,
            focus: Some(focus),
            ..Pressable::new(
                self.id.clone(),
                format!("{} {}", self.title, self.name).into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        placed(el(&STYLES, "module half picture").tag("button"), self.place)
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .observed()
            .child(
                el(&STYLES, "pictureImage")
                    .tag("span")
                    .child(El::new().tag("img").styling(div().child(self.picture))),
            )
            .child(el(&STYLES, "pictureTitle").tag("span").text(self.title))
            .child(el(&STYLES, "pictureName").tag("span").text(self.name))
    }
}

/// A slice of a dock with the app's icon in it, as it shows there. Only a picture.
/// The icon bounces as it changes, not as it first shows.
#[derive(IntoElement)]
pub struct DockPreview {
    name: SharedString,
    picture: AnyElement,
    size: f32,
    /// The picture draws a shadow of its own.
    lifted: bool,
    classes: Vec<(&'static Module, &'static str)>,
}

impl DockPreview {
    /// The icon of that `name`, as the Dock shows it.
    pub fn new(name: impl Into<SharedString>, picture: impl IntoElement) -> DockPreview {
        DockPreview {
            name: name.into(),
            picture: picture.into_any_element(),
            lifted: false,
            size: 52.,
            classes: Vec::new(),
        }
    }

    /// A class of the module of what it stands in, as a `className` it is given.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> DockPreview {
        self.classes.push((module, class));
        self
    }

    /// The app's icon in its own pixels, over the shadow of its own shape rather than its box's.
    pub fn icon(mut self) -> DockPreview {
        self.lifted = true;
        self
    }

    pub fn size(mut self, size: f32) -> DockPreview {
        self.size = size;
        self
    }
}

impl RenderOnce for DockPreview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let first = self.name.clone();
        let shown = window.use_keyed_state("dock-preview", cx, move |_, _| (first, 0usize));
        if shown.read(cx).0 != self.name {
            let name = self.name.clone();
            shown.update(cx, |shown, _| *shown = (name, shown.1 + 1));
        }
        let bounces = shown.read(cx).1;
        let size = format!("{}px", self.size);
        let app = |class: &'static str| {
            el(&STYLES, class)
                .tag("span")
                .style("width", size.clone())
                .style("height", size.clone())
        };
        let desk = (self.classes.iter()).fold(el(&STYLES, "desk"), |desk, (module, class)| {
            desk.class(module, class)
        });
        desk.child(
            el(&STYLES, "dock")
                .child(app("dockApp ghost"))
                .child(app("dockApp ghost"))
                .child(
                    app("dockApp")
                        .child(
                            // The picture stands as the web's `<img>`, which `.dockIcon > img` sizes.
                            el(&STYLES, "dockIcon")
                                .tag("span")
                                // `.dockIcon`'s `drop-shadow()` is kept as its box's shadow, which this takes off.
                                .when(self.lifted, |icon| icon.style("box-shadow", "none"))
                                .when(bounces > 0, |icon| icon.class(&STYLES, "bounce"))
                                .id(("dock-icon", bounces))
                                .child(El::new().tag("img").styling(div().child(self.picture))),
                        )
                        .child(el(&STYLES, "dockDot").tag("i")),
                )
                .child(app("dockApp ghost"))
                .child(el(&STYLES, "dockRule").tag("span"))
                .child(app("dockApp ghost bin")),
        )
    }
}

/// Fills the head's end.
type Aside = Box<dyn FnOnce(El) -> El>;

/// A module's page in the panel: the way back, its title, and what it holds.
#[derive(IntoElement)]
pub struct ControlDetail {
    id: ElementId,
    title: SharedString,
    aside: Option<Aside>,
    beside: Option<AnyElement>,
    on_back: Option<Press>,
    back: Option<SharedString>,
    level: HeadingLevel,
    children: Vec<AnyElement>,
    style: StyleRefinement,
    takes_focus: bool,
}

impl ControlDetail {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> ControlDetail {
        ControlDetail {
            id: id.into(),
            title: title.into(),
            aside: None,
            beside: None,
            on_back: None,
            back: None,
            level: HeadingLevel::H2,
            children: Vec::new(),
            style: StyleRefinement::default(),
            takes_focus: false,
        }
    }

    /// At the head's end: how it stands, or what acts on the whole of it.
    pub fn aside(mut self, aside: impl IntoElement) -> ControlDetail {
        let aside = aside.into_any_element();
        self.aside = Some(Box::new(|end| end.element(aside)));
        self
    }

    /// At the head's end, in words.
    pub(crate) fn aside_said(mut self, aside: crate::said::Said) -> ControlDetail {
        self.aside = Some(Box::new(|end| aside.into(end)));
        self
    }

    /// It stands in place of what was pressed to open it, which is gone with the focus still on it: its title takes the
    /// focus as it opens, whatever held it.
    pub(crate) fn takes_focus(mut self, takes: bool) -> ControlDetail {
        self.takes_focus = takes;
        self
    }

    /// Beside its title.
    pub fn beside(mut self, beside: impl IntoElement) -> ControlDetail {
        self.beside = Some(beside.into_any_element());
        self
    }

    pub fn on_back(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlDetail {
        self.on_back = Some(Rc::new(on));
        self
    }

    /// What Back says where it goes back to something other than all the settings (`text.back`).
    pub fn back(mut self, back: impl Into<SharedString>) -> ControlDetail {
        self.back = Some(back.into());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> ControlDetail {
        self.level = level;
        self
    }
}

impl ParentElement for ControlDetail {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlDetail {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlDetail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        // Opened out from a module, which went with the focus: it lands on the title, so a screen reader says where
        // it is. Once, as it is first drawn, and only where focus is on nothing.
        let title_focus = focus_handle(&sub(&id, "title-focus"), window, cx);
        let opened = window.use_keyed_state(sub(&id, "opened"), cx, |_, _| false);
        if !*opened.read(cx) {
            opened.update(cx, |opened, _| *opened = true);
            match self.takes_focus {
                true => title_focus.focus(window, cx),
                false => focus_where_lost(&title_focus, window, cx),
            }
        }
        let mut back = IconButton::new(
            sub(&id, "back"),
            IconName::Chevron,
            self.back
                .unwrap_or_else(|| words().kit.setup.control_detail.back.into()),
        )
        .size(IconButtonSize::Small)
        // `.back svg { transform: rotate(180deg) }`: the chevron turned to point back, which is its left one.
        .glyph(Icon::new(IconName::ChevronL).size(11.));
        if let Some(on_back) = self.on_back {
            back = back.on_click(move |event, window, cx| on_back(event, window, cx));
        }
        let mut detail = el(&STYLES, "detail")
            // Its identity across frames, which its growing in is kept by.
            .id(sub(&id, "opened-out"))
            .on(gpui_kit::InteractiveElement::id(
                gpui_kit::div(),
                sub(&id, "detail"),
            ))
            // Named as the web's motion names it, by its class: it grows in as it opens, and is gone on Back.
            .finish(|detail| detail.part("detail").into_any_element())
            .refine(&self.style)
            .child(
                el(&STYLES, "detailHead")
                    .tag("header")
                    // A `<header>` outside any section or article is a banner, as Chromium's tree has it; on a settings
                    // page it may be inside the page's section, and isn't one there.
                    .when(!crate::setting_parts::in_section(), |head| {
                        head.on(
                            gpui_kit::InteractiveElement::id(gpui_kit::div(), sub(&id, "head"))
                                .role(Role::Banner),
                        )
                        .observed()
                    })
                    .child(el(&STYLES, "back").styling(back))
                    .child(el(&STYLES, "detailTitle").styling(
                        Heading::new(sub(&id, "title"), self.level, self.title).focus(&title_focus),
                    ))
                    .when_some(self.beside, |head, beside| {
                        head.child(el(&STYLES, "beside").tag("span").element(beside))
                    })
                    .when_some(self.aside, |head, aside| {
                        head.child(aside(el(&STYLES, "detailAside").tag("span")))
                    }),
            );
        for child in self.children {
            detail = detail.element(child);
        }
        detail
    }
}

/// A plain part of the panel on one of the module's classes: the lighter sheet a page's rows lie on (`sheet`), the
/// panel's foot (`foot`), and what stands at the foot's start (`footStart`).
#[derive(IntoElement)]
pub struct ControlPart {
    class: &'static str,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ControlPart {
    /// `ControlSheet`.
    pub fn sheet() -> ControlPart {
        ControlPart::of("sheet")
    }

    /// `ControlFoot`.
    pub fn foot() -> ControlPart {
        ControlPart::of("foot")
    }

    /// `ControlFootStart`.
    pub fn foot_start() -> ControlPart {
        ControlPart::of("footStart")
    }

    fn of(class: &'static str) -> ControlPart {
        ControlPart {
            class,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl ParentElement for ControlPart {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlPart {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlPart {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut part = el(&STYLES, self.class).refine(&self.style);
        for child in self.children {
            part = part.element(child);
        }
        Provide::new(Rc::new(AfterLink::default()), part)
    }
}

/// Whether a [`ControlLink`] was drawn already in the part holding it: each is drawn alone, and one after another
/// (`.link + .link`) keeps beside it, where the first takes the room before it.
#[derive(Default)]
struct AfterLink(Cell<bool>);

/// A link at the panel's foot: a small picture, its title, and a chevron; said off where what it opens is.
#[derive(IntoElement)]
pub struct ControlLink {
    id: ElementId,
    title: SharedString,
    picture: AnyElement,
    off: bool,
    on_click: Option<Press>,
}

impl ControlLink {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        picture: impl IntoElement,
    ) -> ControlLink {
        ControlLink {
            id: id.into(),
            title: title.into(),
            picture: picture.into_any_element(),
            off: false,
            on_click: None,
        }
    }

    pub fn off(mut self, off: bool) -> ControlLink {
        self.off = off;
        self
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlLink {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ControlLink {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said_off = words().kit.setup.control_link.off;
        let name: SharedString = if self.off {
            format!("{} {said_off}", self.title).into()
        } else {
            self.title.clone()
        };
        let after_link = provided::<AfterLink>().is_some_and(|after| after.0.replace(true));
        let (focus, on_click) = remembered(&self.id, &self.title, self.on_click, window, cx);
        let (root, pointer) = Pressable {
            on_click,
            focus: Some(focus),
            ..Pressable::new(self.id.clone(), name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        el(&STYLES, "link")
            .tag("button")
            // `.link + .link`.
            .when(after_link, |link| link.style("margin-left", "2px"))
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .observed()
            .child(
                el(
                    &STYLES,
                    if self.off {
                        "linkPicture faded"
                    } else {
                        "linkPicture"
                    },
                )
                .tag("span")
                .element(self.picture),
            )
            .child(
                El::new()
                    .tag("span")
                    .text(if self.off {
                        format!("{} ", self.title)
                    } else {
                        self.title.to_string()
                    })
                    .when(self.off, |words| {
                        words.child(el(&STYLES, "linkOff").tag("span").text(said_off))
                    }),
            )
            .child(
                el(&STYLES, "linkChevron")
                    .tag("svg")
                    .styling(Icon::new(IconName::Chevron).size(10.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{div, px};

    use super::*;
    use crate::harness::{after, app, open, painted};

    #[test]
    fn says_an_agent_needs_you_in_the_words_it_is_given() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let codex = AgentGlance {
                id: "codex".into(),
                name: "Codex".into(),
                brand: None,
                line: "Signed out".into(),
                tone: Some(ControlTone::Yours),
            };
            div()
                .w(px(400.))
                .child(ControlAgents::new(vec![codex]).text(ControlLineText {
                    yours: "waits on you",
                }))
                .into_any_element()
        });
        let said = painted(cx);
        assert!(said.contains("waits on you"), "{said}");
    }

    /// The Dock's icon bounces as another is put there, not as it is first shown, and not at all with less motion.
    #[test]
    fn the_docks_icon_bounces_when_it_changes() {
        use gpui_kit::{Styled as _, VisualTestContext};
        use std::{cell::Cell, rc::Rc, time::Duration};

        fn top(cx: &mut VisualTestContext) -> f32 {
            let red = Some(gpui_kit::rgb(0xff0000).into());
            cx.update(|window, _| {
                (window.painted_quads().iter())
                    .find(|quad| quad.background.as_solid() == red)
                    .expect("the picture")
                    .bounds
                    .origin
                    .y
                    .0
            })
        }

        for reduced in [false, true] {
            let name = Rc::new(Cell::new("cobalt"));
            let held = name.clone();
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let picture = div().size_full().bg(gpui_kit::rgb(0xff0000));
                DockPreview::new(held.get(), picture).into_any_element()
            });
            cx.update(|_, cx| cx.set_reduce_motion(reduced));
            after(Duration::from_millis(1000), cx);
            let still = top(cx);
            name.set("ink");
            cx.update(|window, _| window.refresh());
            after(Duration::from_millis(16), cx);
            after(Duration::from_millis(180), cx);
            let up = top(cx);
            after(Duration::from_millis(1000), cx);
            assert_eq!(top(cx), still);
            if reduced {
                assert_eq!(up, still);
            } else {
                assert!(up < still - 10., "{up} from {still}");
            }
        }
    }
}
