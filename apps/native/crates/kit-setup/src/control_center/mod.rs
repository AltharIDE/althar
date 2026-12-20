//! `setup/ControlCenter`: settings as a panel from the window's bar, the way the Mac's Control Center opens from its
//! menu bar, over whatever the person was looking at. Modules say where each thing stands at a glance, each as large
//! as it matters, set in a grid of columns and rows ([`ControlGrid`]); what changes often is one press on a round
//! switch ([`ControlToggle`]); what matters least is a quiet link in the foot ([`ControlLink`]). Any of them opens out
//! in place ([`ControlDetail`]) and steps back. The panel grows to fit what is open in it, as wide as the consumer
//! says. It is a [`Popover`]: Escape and a press outside close it, unless it is `holding` something under way.
//!
//! Focus follows what is open: into an opened module's title, and back to the module or link it came from, so a
//! keyboard carries on where it was ([`Opened`]).
//!
//! The web file is one; it is split here by what each part does: the panel (here), the modules ([`modules`]), what a
//! module shows at a glance ([`glance`]), the pictures ([`picture`]) and a module opened out, with the foot
//! ([`detail`]).
//!
//! What GPUI can't do, and how it is met:
//! - `backdrop-filter: var(--frost-blur)` (the panel's and the Dock's frost): GPUI draws no backdrop filter, so the
//!   frost is its colour alone, the page under it unblurred.
//! - `filter: drop-shadow()` on a picture and `filter: grayscale(1)` on a faded link's picture: GPUI has no filters on
//!   a part; the picture is drawn without them.
//! - `@container (max-width: 140px)`: a module reads its own width as it was last laid out and lays itself out again
//!   when that crosses 140px, on the frame after, as `FormRow` does.
//! - `grid-auto-rows: var(--row)`: GPUI's grid has only `repeat(n, minmax(0, 1fr))`, so a grid with a row unit counts
//!   the rows its parts are placed on (as they're laid out, on the frame after) and is that many rows tall.

mod detail;
mod glance;
mod modules;
mod picture;

use std::{cell::RefCell, rc::Rc, time::Instant};

use althar_kit::{
    ActiveTheme,
    control::{eased_number_over, focus_handle, shadows},
    motion::reduced_motion,
    primitives::{
        Align, EscapeKey, InitialFocus, OpenWith, Opener, Outside, Placement, Popover,
        PopoverProps, Provide, provided,
    },
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Display, Element, ElementId, FlexDirection, FocusHandle,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, RenderOnce,
    SharedString, Style, Styled, Window, div, px,
};
use serde::Deserialize;

pub use althar_words::types::{
    ControlCenterText, ControlDetailText, ControlLineText, ControlLinkText,
};
pub use detail::{
    ControlDetail, ControlDetailProps, ControlFoot, ControlFootStart, ControlLink,
    ControlLinkProps, ControlSheet, DetailText, LinkText,
};
pub use glance::{
    AgentGlance, ControlAgents, ControlLine, ControlMarks, ControlWords, Glance, LineText,
    LineTone, MarkGlance,
};
pub use modules::{
    ControlGrid, ControlGridProps, ControlModule, ControlPlace, ControlToggle, ControlToggleProps,
};
pub use picture::{ControlPicture, DockPreview};

/// The kit's words for the panel: its name (`controlCenterText`).
pub fn control_center_text() -> &'static ControlCenterText {
    &words().kit.setup.control_center
}

/// The panel's words, each in place of the kit's where given (`text?: Partial<ControlCenterText>`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CenterText {
    /// What the panel is, for assistive technology: Settings.
    pub label: Option<SharedString>,
}

/// What a story's JSON gives the panel, beside its trigger, what is open in it and its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlCenterProps {
    /// Open, where the consumer holds it; `None` where it holds itself.
    pub open: Option<bool>,
    pub default_open: bool,
    /// How wide it is, in px, for what is open in it: 440 at rest; a card, a little wider at 480, for one thing done
    /// a step at a time; or opened out, for a part that needs the room.
    pub width: f32,
    /// Something in it is under way: a press outside doesn't close it. Escape still does, through
    /// `on_escape_key_down`.
    pub holding: bool,
    pub text: CenterText,
}

impl Default for ControlCenterProps {
    fn default() -> ControlCenterProps {
        ControlCenterProps {
            open: None,
            default_open: false,
            width: 440.,
            holding: false,
            text: CenterText::default(),
        }
    }
}

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnEscape = Rc<dyn Fn(&mut EscapeKey, &mut Window, &mut App)>;

/// Settings, as a panel from the window's bar: `ControlCenter::new("settings", IconButton::new(…)).child(grid)`.
#[derive(IntoElement)]
pub struct ControlCenter {
    id: ElementId,
    trigger: OpenWith,
    props: ControlCenterProps,
    children: Vec<AnyElement>,
    on_open_change: Option<OnOpenChange>,
    on_escape_key_down: Option<OnEscape>,
}

impl ControlCenter {
    /// What opens it: the button in the bar.
    pub fn new(id: impl Into<ElementId>, trigger: impl Opener) -> ControlCenter {
        ControlCenter {
            id: id.into(),
            trigger: OpenWith(Box::new(move |opening| trigger.opening(opening))),
            props: ControlCenterProps::default(),
            children: Vec::new(),
            on_open_change: None,
            on_escape_key_down: None,
        }
    }

    pub fn props(mut self, props: ControlCenterProps) -> ControlCenter {
        self.props = props;
        self
    }

    pub fn open(mut self, open: bool) -> ControlCenter {
        self.props.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> ControlCenter {
        self.props.default_open = open;
        self
    }

    pub fn width(mut self, width: f32) -> ControlCenter {
        self.props.width = width;
        self
    }

    pub fn holding(mut self, holding: bool) -> ControlCenter {
        self.props.holding = holding;
        self
    }

    pub fn text(mut self, text: CenterText) -> ControlCenter {
        self.props.text = text;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ControlCenter {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Escape, before it closes: prevent the default to step back out of an opened module instead.
    pub fn on_escape_key_down(
        mut self,
        on: impl Fn(&mut EscapeKey, &mut Window, &mut App) + 'static,
    ) -> ControlCenter {
        self.on_escape_key_down = Some(Rc::new(on));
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
        let id = self.id;
        let props = self.props;
        let theme = cx.theme().tokens;
        let label = props
            .text
            .label
            .clone()
            .unwrap_or_else(|| control_center_text().label.into());
        // `transition: width var(--fold) var(--ease-fold)`, none with less motion.
        let width = match reduced_motion(cx) {
            true => props.width,
            false => eased_number_over(
                (id.clone(), "width"),
                props.width,
                tokens::FOLD,
                tokens::EASE_FOLD,
                window,
                cx,
            ),
        };
        let opened = window
            .use_keyed_state(
                (id.clone(), "opened"),
                cx,
                |_, _| Rc::new(Opened::default()),
            )
            .read(cx)
            .clone();
        let mut popover = Popover::new(id.clone(), self.trigger, label.clone())
            .props(PopoverProps {
                label,
                placement: Placement::Below,
                align: Align::End,
                width: Some(width),
                padded: false,
                initial_focus: InitialFocus::Panel,
                open: props.open,
                default_open: props.default_open,
                hover: false,
            })
            // `.panel`: frosted paper, its own radius and lift, after the Popover's own look.
            .max_w(window.viewport_size().width - px(24.))
            .overflow_x_hidden()
            .border_0()
            .rounded(px(20.))
            .bg(colour(theme.frost))
            .shadow(shadows(theme.lift_frost));
        if let Some(on) = self.on_open_change {
            popover = popover.on_open_change(move |open, window, cx| on(open, window, cx));
        }
        if let Some(on) = self.on_escape_key_down {
            popover = popover.on_escape_key_down(move |key, window, cx| on(key, window, cx));
        }
        if props.holding {
            popover = popover
                .on_interact_outside(|outside: &mut Outside, _, _| outside.prevent_default());
        }
        popover.child(Provide::new(
            opened,
            Fit::new((id, "fit")).child(div().p(px(12.)).children(self.children)),
        ))
    }
}

/* ---- what is opened, remembered ---------------------------------------------------- */

/// The module last opened out, by its title: it takes focus again when the person steps back to all of them. The
/// panel gives it to every part inside it.
#[derive(Default)]
pub struct Opened {
    last: RefCell<Option<SharedString>>,
}

impl Opened {
    /// A module opens out.
    pub fn mark(&self, title: &SharedString) {
        self.last.replace(Some(title.clone()));
    }

    /// Whether this module is the one stepped back from; asking clears it.
    pub fn take(&self, title: &SharedString) -> bool {
        let mut last = self.last.borrow_mut();
        if last.as_ref() != Some(title) {
            return false;
        }
        *last = None;
        true
    }
}

/// Focus went with what was open: nothing is focused, or what is was not drawn this frame (the page's body, on the
/// web).
pub fn focus_lost(window: &Window, cx: &App) -> bool {
    window
        .focused(cx)
        .is_none_or(|focused| !focused.contains_focused(window, cx))
}

/// A part that opens out, remembered by its title (`useRemembered`): its focus handle, and what it calls as it opens.
/// It takes focus again as it comes back, when the person steps back to all of them and focus went with what was
/// open: after the frame that draws it, when what was open is gone.
pub(crate) fn remembered(
    id: &ElementId,
    title: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> (FocusHandle, Rc<dyn Fn()>) {
    let focus = focus_handle(id, window, cx);
    let opened = provided::<Opened>();
    if let Some(opened) = &opened
        && opened.take(title)
    {
        let focus = focus.clone();
        window.defer(cx, move |window, cx| {
            if focus_lost(window, cx) {
                focus.focus(window, cx);
            }
        });
    }
    let title = title.clone();
    let mark = Rc::new(move || {
        if let Some(opened) = &opened {
            opened.mark(&title);
        }
    });
    (focus, mark)
}

/* ---- what is open, at its own height ----------------------------------------------- */

/// What is open, at its own height (`Fit`): the panel follows it, so it moves from one to the next rather than
/// jumping, as `transition: height var(--fold) var(--ease-fold)` follows the height a `ResizeObserver` measures. Its
/// first height is its content's at once; with less motion every one is.
pub struct Fit {
    id: ElementId,
    children: Vec<AnyElement>,
    inner: Option<AnyElement>,
}

impl Fit {
    pub fn new(id: impl Into<ElementId>) -> Fit {
        Fit {
            id: id.into(),
            children: Vec::new(),
            inner: None,
        }
    }
}

impl ParentElement for Fit {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// What it keeps between frames: its content's height as last measured, and the glide it is on.
#[derive(Default)]
struct Fitting {
    was: Option<Pixels>,
    glide: Option<Glide>,
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: Instant,
}

impl Glide {
    fn at(&self, now: Instant) -> Option<f32> {
        let elapsed = now.saturating_duration_since(self.since);
        (elapsed < tokens::FOLD).then(|| {
            let progress =
                tokens::EASE_FOLD.sample(elapsed.as_secs_f32() / tokens::FOLD.as_secs_f32());
            self.from + (self.to - self.from) * progress
        })
    }
}

pub struct Fitted {
    inner: LayoutId,
}

impl Element for Fit {
    type RequestLayoutState = Fitted;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Fitted) {
        let now = cx.background_executor().now();
        let reduced = cx.reduce_motion();
        let height = window.with_element_state(id.expect("keyed"), |state, _| {
            let mut fitting: Fitting = state.unwrap_or_default();
            let gliding = fitting.glide.and_then(|glide| glide.at(now));
            if gliding.is_none() {
                fitting.glide = None;
            }
            let height = match reduced {
                true => None,
                false => gliding.map(px).or(fitting.was),
            };
            (height, fitting)
        });
        let mut inner = div()
            .flex_shrink_0()
            .children(self.children.drain(..))
            .into_any_element();
        let inner_id = inner.request_layout(window, cx);
        self.inner = Some(inner);
        // `.fit`: `flex: none`, clipped, at the height it glides through.
        let mut style = Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.,
            ..Style::default()
        };
        if let Some(height) = height {
            style.size.height = height.into();
        }
        (
            window.request_layout(style, [inner_id], cx),
            Fitted { inner: inner_id },
        )
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        fitted: &mut Fitted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let now = cx.background_executor().now();
        let reduced = cx.reduce_motion();
        let to = window.layout_bounds(fitted.inner).size.height;
        let (gliding, told) = window.with_element_state(id.expect("keyed"), |state, _| {
            let mut fitting: Fitting = state.unwrap_or_default();
            // Mid-glide, from where it is drawn now.
            let from = match fitting.glide {
                Some(_) => Some(bounds.size.height),
                None => fitting.was,
            };
            let told = fitting.was != Some(to);
            fitting.was = Some(to);
            if let Some(from) = from
                && (from - to).abs() >= px(0.5)
                && !reduced
                && told
            {
                fitting.glide = Some(Glide {
                    from: from.into(),
                    to: to.into(),
                    since: now,
                });
            }
            if reduced {
                fitting.glide = None;
            }
            ((fitting.glide.is_some(), told), fitting)
        });
        // A new height is laid out next frame, and a glide drawn frame by frame.
        if gliding || told && !reduced {
            window.request_animation_frame();
        }
        let inner = self.inner.as_mut().expect("laid out");
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            inner.prepaint(window, cx)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Fitted,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let inner = self.inner.as_mut().expect("laid out");
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            inner.paint(window, cx)
        });
    }
}
