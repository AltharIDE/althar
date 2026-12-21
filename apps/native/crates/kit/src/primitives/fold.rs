//! `primitives/Fold`: everything that opens, opening the same way (Radix's `Collapsible`). The height eases out from
//! the row over `--fold` on `--ease-fold`, and the content settles 6 px down as it fades in, 60 ms behind; folding,
//! it fades over `--exit` as the height closes. With less motion it is open or shut at once.
//!
//! What is inside isn't made until it first opens ([`Fold::eager`] makes it at once). It is then kept while it is
//! shut, as the web keeps it mounted and inert: once it has folded away it is laid out but not drawn, so what it holds
//! keeps its state (a field its text) and is out of the tab order and the accessibility tree.

use std::{f32::consts::PI, rc::Rc, time::Instant};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Refineable, RenderOnce, SharedString, StyleRefinement, Styled,
    Transformation, Window, canvas, div, prelude::FluentBuilder as _, px, radians, svg,
};

use crate::primitives::handlers::Then;
use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt},
    control::{eased_number_over, focus_handle},
    foundations::{Icon, IconName, icon::drawing},
    motion::{Transform, moved},
    primitives::{
        overlay::{OnOpenChange, Opener, Opening, Trigger, opener},
        provide::{Provide, provided},
    },
    theme::colour,
};

/// What a disclosure keeps: open, where nothing outside says, and whether it has ever been open.
struct Kept {
    own: bool,
    shown: bool,
}

/// What a [`Disclosure`] gives its trigger and its fold.
struct DisclosureCx {
    id: ElementId,
    open: bool,
    shown: bool,
    toggle: Then,
}

/// One thing that opens: a [`DisclosureTrigger`] and its [`Fold`], anywhere inside.
#[derive(IntoElement)]
pub struct Disclosure {
    id: ElementId,
    open: Option<bool>,
    default_open: bool,
    busy: bool,
    on_open_change: Option<OnOpenChange>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Disclosure {
    pub fn new(id: impl Into<ElementId>) -> Disclosure {
        Disclosure {
            id: id.into(),
            open: None,
            default_open: false,
            busy: false,
            on_open_change: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub fn open(mut self, open: bool) -> Disclosure {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> Disclosure {
        self.default_open = open;
        self
    }

    /// Its content is still arriving (`aria-busy`).
    pub fn busy(mut self, busy: bool) -> Disclosure {
        self.busy = busy;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Disclosure {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl ParentElement for Disclosure {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Disclosure {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Disclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let default_open = self.default_open;
        let kept = window.use_keyed_state((self.id.clone(), "disclosure"), cx, move |_, _| Kept {
            own: default_open,
            shown: default_open,
        });
        let open = self.open.unwrap_or(kept.read(cx).own);
        if open && !kept.read(cx).shown {
            kept.update(cx, |kept, _| kept.shown = true);
        }
        let toggle = {
            let (kept, controlled, on) = (kept.clone(), self.open, self.on_open_change.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let next = !controlled.unwrap_or(kept.read(cx).own);
                kept.update(cx, |kept, _| {
                    if controlled.is_none() {
                        kept.own = next;
                    }
                });
                if let Some(on) = &on {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };
        let disclosure = Rc::new(DisclosureCx {
            id: self.id.clone(),
            open,
            shown: kept.read(cx).shown,
            toggle,
        });
        let mut root = div().id(self.id).children(self.children);
        root.style().refine(&self.style);
        Provide::new(
            disclosure,
            root.aria(Aria {
                busy: self.busy,
                ..Aria::default()
            }),
        )
    }
}

/// The button that opens it: pressed, by the pointer, Enter or Space, it opens or shuts its disclosure, and it says
/// whether it is open (`aria-expanded`).
#[derive(IntoElement)]
pub struct DisclosureTrigger {
    trigger: Box<dyn FnOnce(Opening) -> (AnyElement, bool)>,
}

impl DisclosureTrigger {
    pub fn new(trigger: impl Opener) -> DisclosureTrigger {
        DisclosureTrigger {
            trigger: opener(trigger),
        }
    }
}

impl RenderOnce for DisclosureTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(disclosure) = provided::<DisclosureCx>() else {
            return (self.trigger)(Opening {
                popup: None,
                expanded: None,
                description: None,
                focus: cx.focus_handle(),
            })
            .0;
        };
        let focus = focus_handle(&(disclosure.id.clone(), "trigger").into(), window, cx);
        let (trigger, _) = (self.trigger)(Opening {
            popup: None,
            expanded: Some(disclosure.open),
            description: None,
            focus,
        });
        let (click, enter, space) = (
            disclosure.toggle.clone(),
            disclosure.toggle.clone(),
            disclosure.toggle.clone(),
        );
        Trigger::new(trigger, Rc::new(std::cell::Cell::new(None)))
            .id((disclosure.id.clone(), "press"))
            .on_click(move |_, window, cx| click(window, cx))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "enter" && !key.modifiers.modified() && !event.is_held {
                    enter(window, cx);
                    window.prevent_default();
                }
            })
            .on_key_up(move |event, window, cx| {
                let key = &event.keystroke;
                if key.key == "space" && !key.modifiers.modified() {
                    space(window, cx);
                    window.prevent_default();
                }
            })
            .into_any_element()
    }
}

/// What a fold keeps: its content's height as last laid out, and when it last opened or shut, for its fade.
#[derive(Default)]
struct FoldKept {
    height: Option<Pixels>,
    /// Open or shut, and since when and from what opacity: never, for what was drawn so from the start.
    since: Option<(bool, Option<(Instant, f32)>)>,
}

/// The inner's opacity `elapsed` after it opened or shut at opacity `from`: in over `--enter` 60 ms late, out over
/// `--exit`. Turned back part way, it goes on from where it was, over as much of its time as it has left to go, as a
/// CSS transition reversed part way is shortened.
fn faded(open: bool, elapsed: std::time::Duration, from: f32) -> (f32, bool) {
    let (delay, duration, to) = match open {
        true => (std::time::Duration::from_millis(60), tokens::ENTER, 1.),
        false => (std::time::Duration::ZERO, tokens::EXIT, 0.),
    };
    let duration = duration.mul_f32((to - from).abs());
    let run = elapsed.saturating_sub(delay);
    let done = run >= duration;
    let t = match done {
        true => 1.,
        false => tokens::EASE_OUT.sample(run.as_secs_f32() / duration.as_secs_f32()),
    };
    (from + (to - from) * t, done)
}

/// Draws a fold of `children`, open as `open` says, its height and fade eased from where they were.
#[allow(clippy::too_many_arguments)]
fn fold(
    id: ElementId,
    open: bool,
    made: bool,
    bleed: bool,
    children: Vec<AnyElement>,
    style: StyleRefinement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let kept: Entity<FoldKept> =
        window.use_keyed_state((id.clone(), "fold"), cx, |_, _| FoldKept::default());
    let now = cx.background_executor().now();
    let reduced = cx.reduce_motion();
    // How open its height is: 0 to 1 over --fold on --ease-fold, from where it was.
    let openness = match reduced {
        true => {
            if open {
                1.
            } else {
                0.
            }
        }
        false => eased_number_over(
            (id.clone(), "height"),
            if open { 1. } else { 0. },
            tokens::FOLD,
            tokens::EASE_FOLD,
            window,
            cx,
        ),
    };
    let since = match kept.read(cx).since {
        Some((was, since)) if was == open => since,
        Some((was, since)) => {
            // From where the fade it turns back from had got to.
            let from = match (reduced, since) {
                (true, _) | (_, None) => {
                    if was {
                        1.
                    } else {
                        0.
                    }
                }
                (false, Some((since, from))) => {
                    faded(was, now.saturating_duration_since(since), from).0
                }
            };
            kept.update(cx, |kept, _| kept.since = Some((open, Some((now, from)))));
            Some((now, from))
        }
        None => {
            // First drawn as it is: nothing fades.
            kept.update(cx, |kept, _| kept.since = Some((open, None)));
            None
        }
    };
    let (opacity, faded_done) = match (reduced, since) {
        (true, _) | (_, None) => (if open { 1. } else { 0. }, true),
        (false, Some((since, from))) => faded(open, now.saturating_duration_since(since), from),
    };
    if !faded_done {
        window.request_animation_frame();
    }
    let gone = !open && openness <= 0. && faded_done;
    let height = kept.read(cx).height;
    let measure = {
        let kept = kept.clone();
        canvas(
            move |bounds, _, cx| {
                if kept.read(cx).height != Some(bounds.size.height) {
                    kept.update(cx, |kept, _| kept.height = Some(bounds.size.height));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    };
    let inner = div()
        .relative()
        .flex_none()
        .when(bleed, |inner| inner.mx(px(-8.)).px(px(8.)))
        .children(made.then_some(children).into_iter().flatten())
        .child(measure);
    let mut outer = div()
        .id(id)
        .overflow_hidden()
        .flex()
        .flex_col()
        .map(|outer| match (open && openness >= 1., height) {
            // Open and still: as tall as what it holds, so what it holds may grow.
            (true, _) => outer,
            (false, Some(height)) => outer.h(height * openness),
            (false, None) => outer.h(px(0.)),
        });
    outer.style().refine(&style);
    match gone {
        // Folded away: laid out but not drawn, so what it holds keeps its state and its width, as the web keeps it
        // mounted, and is out of the tab order and the accessibility tree, as the web's inert content is.
        true => outer
            .child(Unpainted(inner.into_any_element()))
            .into_any_element(),
        false => outer
            .child(moved(
                inner,
                Transform {
                    dy: -6. * (1. - openness),
                    opacity,
                    ..Transform::NONE
                },
            ))
            .into_any_element(),
    }
}

/// What a fold holds once it has folded away: laid out, so its parts keep their state across frames and it is as wide
/// as it was, and neither prepainted nor painted, so nothing of it is drawn, hit, focused or read.
struct Unpainted(AnyElement);

impl gpui_kit::Element for Unpainted {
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
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui_kit::LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        _: gpui_kit::Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        _: gpui_kit::Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// The part of a [`Disclosure`] that opens and folds away.
#[derive(IntoElement)]
pub struct Fold {
    bleed: bool,
    eager: bool,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Default for Fold {
    fn default() -> Fold {
        Fold::new()
    }
}

impl Fold {
    pub fn new() -> Fold {
        Fold {
            bleed: true,
            eager: false,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Rows inside keep their hover background past the column's edge; off for sheets that are flush.
    pub fn bleed(mut self, bleed: bool) -> Fold {
        self.bleed = bleed;
        self
    }

    /// Makes the content before it first opens.
    pub fn eager(mut self, eager: bool) -> Fold {
        self.eager = eager;
        self
    }
}

impl ParentElement for Fold {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Fold {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Fold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (id, open, shown) = match provided::<DisclosureCx>() {
            Some(disclosure) => (
                ElementId::from((disclosure.id.clone(), "content")),
                disclosure.open,
                disclosure.shown,
            ),
            None => (ElementId::from("fold"), false, false),
        };
        fold(
            id,
            open,
            shown || self.eager,
            self.bleed,
            self.children,
            self.style,
            window,
            cx,
        )
    }
}

/// What shows while `open`, opening and folding away as a fold does, with no trigger of its own. The web keeps what it
/// last showed as it folds; here the consumer goes on drawing it until it has folded away.
#[derive(IntoElement)]
pub struct Unfold {
    id: ElementId,
    open: bool,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Unfold {
    pub fn new(id: impl Into<ElementId>, open: bool) -> Unfold {
        Unfold {
            id: id.into(),
            open,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl ParentElement for Unfold {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Unfold {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Unfold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        fold(
            self.id,
            self.open,
            true,
            false,
            self.children,
            self.style,
            window,
            cx,
        )
    }
}

/// The chevron that says a row opens: it turns half a turn when open, over `--fold`, its disclosure's state unless told.
///
/// Still, it is the icon's own picture, pointing down or up, as the web's rotated layer lands pixel for pixel on the
/// drawing turned over. While it turns, it is the same drawing as GPUI's SVG, rotated about its middle, as the web's
/// `transform: rotate()` turns it.
#[derive(IntoElement)]
pub struct Caret {
    id: Option<SharedString>,
    open: Option<bool>,
    style: StyleRefinement,
}

impl Default for Caret {
    fn default() -> Caret {
        Caret::new()
    }
}

impl Caret {
    pub fn new() -> Caret {
        Caret {
            id: None,
            open: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn open(mut self, open: bool) -> Caret {
        self.open = Some(open);
        self
    }

    /// Names it, where several carets turn in one disclosure.
    pub fn id(mut self, id: impl Into<SharedString>) -> Caret {
        self.id = Some(id.into());
        self
    }
}

impl Styled for Caret {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The caret's size, as `Caret` gives its `Icon`.
const CARET: f32 = 10.;

impl RenderOnce for Caret {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let disclosure = provided::<DisclosureCx>();
        let open = self
            .open
            .or_else(|| disclosure.as_ref().map(|disclosure| disclosure.open))
            .unwrap_or(false);
        let id: ElementId = match (&disclosure, self.id) {
            (Some(disclosure), Some(id)) => (disclosure.id.clone(), id).into(),
            (Some(disclosure), None) => (disclosure.id.clone(), "caret").into(),
            (None, Some(id)) => id.into(),
            (None, None) => "caret".into(),
        };
        let turned = match cx.reduce_motion() {
            true => {
                if open {
                    1.
                } else {
                    0.
                }
            }
            false => eased_number_over(
                (id, "turn"),
                if open { 1. } else { 0. },
                tokens::FOLD,
                tokens::EASE_FOLD,
                window,
                cx,
            ),
        };
        let ink = colour(cx.theme().tokens.t_4);
        if turned <= 0. || turned >= 1. {
            let mut caret = Icon::new(if turned >= 1. {
                IconName::ChevronU
            } else {
                IconName::ChevronD
            })
            .size(CARET)
            .text_color(ink);
            caret.style().refine(&self.style);
            return caret.into_any_element();
        }
        let mut caret = svg()
            .flex_none()
            .size(px(CARET))
            .data(drawing(IconName::ChevronD.file(), CARET).as_bytes())
            .text_color(ink)
            .with_transformation(Transformation::rotate(radians(PI * turned)));
        caret.style().refine(&self.style);
        caret.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use althar_tokens as tokens;

    use super::faded;

    #[test]
    fn content_fades_in_late_and_out_at_once() {
        // Opening, it waits 60 ms, then fades in over --enter.
        assert_eq!(faded(true, Duration::from_millis(30), 0.), (0., false));
        let (partway, _) = faded(true, Duration::from_millis(60) + tokens::ENTER / 2, 0.);
        assert!(0. < partway && partway < 1.);
        assert_eq!(
            faded(true, Duration::from_millis(60) + tokens::ENTER, 0.),
            (1., true)
        );
        // Shutting, it fades out over --exit straight away.
        let (going, _) = faded(false, tokens::EXIT / 2, 1.);
        assert!(0. < going && going < 1.);
        assert_eq!(faded(false, tokens::EXIT, 1.), (0., true));
    }

    /// Turned back part way, it goes on from where it had got to, and takes only the time left of its way.
    #[test]
    fn a_fade_turned_back_goes_on_from_where_it_was() {
        assert_eq!(faded(false, Duration::ZERO, 0.4), (0.4, false));
        let (going, _) = faded(false, tokens::EXIT.mul_f32(0.2), 0.4);
        assert!(0. < going && going < 0.4);
        assert_eq!(faded(false, tokens::EXIT.mul_f32(0.4), 0.4), (0., true));
        // Opening again, it waits its 60 ms first, as a transition's delay isn't shortened.
        assert_eq!(faded(true, Duration::from_millis(30), 0.4), (0.4, false));
    }
}

#[cfg(all(test, feature = "test-support"))]
mod kept {
    use std::time::Duration;

    use gpui_kit::{IntoElement, ParentElement, VisualTestContext, accesskit};

    use super::{Disclosure, DisclosureTrigger, Fold};
    use crate::primitives::{
        Button, Field,
        harness::{after, app, click, nodes, open},
    };

    fn node(role: accesskit::Role, cx: &mut VisualTestContext) -> Option<crate::observe::Node> {
        nodes(cx).into_iter().find(|node| node.node.role() == role)
    }

    /// Folded away, what it holds is kept, as the web keeps it mounted: a field's text is there when it opens again,
    /// and while it is shut the field is in neither the tab order nor the accessibility tree.
    #[test]
    fn a_field_keeps_its_text_across_a_fold() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Disclosure::new("more")
                .default_open(true)
                .child(DisclosureTrigger::new(Button::new("toggle", "More")))
                .child(Fold::new().child(Field::new("note").aria_label("Note")))
                .into_any_element()
        });
        let field = node(accesskit::Role::TextInput, cx).expect("a field");
        click(field.bounds.center(), cx);
        cx.simulate_input("kept");
        after(Duration::ZERO, cx);
        let field = node(accesskit::Role::TextInput, cx).expect("a field");
        assert_eq!(field.node.value(), Some("kept"));
        let button = node(accesskit::Role::Button, cx).expect("its trigger");
        click(button.bounds.center(), cx);
        after(Duration::from_secs(1), cx);
        after(Duration::from_secs(1), cx);
        assert_eq!(
            node(accesskit::Role::Button, cx).and_then(|button| button.node.is_expanded()),
            Some(false)
        );
        assert!(node(accesskit::Role::TextInput, cx).is_none());
        // Still as wide as the field it holds.
        let shut = node(accesskit::Role::Button, cx).expect("its trigger");
        assert_eq!(shut.bounds, button.bounds);
        click(shut.bounds.center(), cx);
        after(Duration::from_secs(1), cx);
        let field = node(accesskit::Role::TextInput, cx).expect("a field");
        assert_eq!(field.node.value(), Some("kept"));
    }
}
