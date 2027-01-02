//! `primitives/Fold`: everything that opens, opening the same way (Radix's `Collapsible`), drawn from its module
//! (`Fold.module.css`): `.fold` is a grid of one row, 0fr shut and 1fr open, and `.inner` settles 6 px down over
//! `--fold` on `--ease-fold` as it fades in over `--enter`, 60 ms behind; folding, it fades over `--exit`. With less
//! motion it is open or shut at once.
//!
//! A [`Fold`]'s height doesn't ease, as the web's doesn't: Radix measures its content with the panel's transitions
//! off each time it opens or shuts, so its row is 1fr or 0fr at once and only what is inside moves. An [`Unfold`],
//! a plain element, eases its row, which is eased here in Rust: the engine eases no size. The [`Caret`]'s half turn
//! is drawn here too, as the engine draws no `transform` that rotates.
//!
//! What is inside isn't made until it first opens ([`Fold::eager`] makes it at once). It is then kept while it is
//! shut, as the web keeps it mounted and inert: once it has folded away it is laid out but not drawn, so what it holds
//! keeps its state (a field its text) and is out of the tab order and the accessibility tree.

use std::{f32::consts::PI, rc::Rc};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Pixels, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Transformation, Window,
    div, px, radians, svg,
};

use crate::primitives::handlers::Then;
use crate::{
    aria::{Aria, AriaExt},
    control::{eased_number_over, focus_handle},
    css::{Module, el},
    foundations::{Icon, IconName, icon::drawing},
    observe::{Looped, ObservePart as _},
    primitives::{
        overlay::{OnOpenChange, Opening, Presses, Trigger, opener},
        provide::{Provide, provided},
    },
};

static STYLES: Module = Module::new("primitives/Fold/Fold.module.css");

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
    pub fn new(trigger: impl Presses) -> DisclosureTrigger {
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
        // A button on the web, so Tab goes to it, whatever draws it.
        let focus =
            focus_handle(&(disclosure.id.clone(), "trigger").into(), window, cx).tab_stop(true);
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

/// Draws a fold of `children`, open as `open` says: `.fold`, a grid of one row, 0fr shut and 1fr open, and `.inner`
/// in it, which fades and settles as the module's transitions say. Where it `eases` (an [`Unfold`]), its row is eased
/// here from where it was, over `--fold` on `--ease-fold`, as the web's `grid-template-rows` transition eases it: the
/// engine eases no size.
#[allow(clippy::too_many_arguments)]
fn fold(
    id: ElementId,
    open: bool,
    made: bool,
    bleed: bool,
    eases: bool,
    children: Vec<AnyElement>,
    // Made only while any of it shows.
    shows: Option<Make>,
    style: StyleRefinement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let rest = if open { 1. } else { 0. };
    // Whether it has opened or shut since it was drawn: until then only what it holds sizes it.
    let turned = window.use_keyed_state((id.clone(), "turned"), cx, |_, _| (open, false));
    let turned = turned.update(cx, |(was, turned), _| {
        *turned |= *was != open;
        *turned
    });
    // How open its row is.
    let openness = match eases && !cx.reduce_motion() {
        true => eased_number_over(
            (id.clone(), "height"),
            rest,
            tokens::FOLD,
            tokens::EASE_FOLD,
            window,
            cx,
        ),
        false => rest,
    };
    // Folded away: laid out but not drawn, so what it holds keeps its state and its width, as the web keeps it
    // mounted, and is out of the tab order and the accessibility tree, as the web's inert content is.
    let gone = !open && openness <= 0.;
    let mut children = children;
    if !gone && let Some(make) = shows {
        children.push(make(window, cx));
    }
    let mut inner = el(&STYLES, if bleed { "inner bleed" } else { "inner" })
        .on(div().id("inner"))
        // Shut, it is `visibility: hidden`, which GPUI draws as nothing at all: here what it holds isn't drawn
        // once it has folded away, and it is itself, at the opacity it has, as the web's capture reads it.
        .finish(|host| host.visible().part("inner").into_any_element());
    for child in made.then_some(children).into_iter().flatten() {
        inner = match gone {
            true => inner.element(Unpainted(child)),
            false => inner.element(child),
        };
    }
    let mut outer = el(&STYLES, "fold")
        .id(id.clone())
        .attr("data-state", if open { "open" } else { "closed" })
        .on(div().id(id))
        .refine(&style)
        .finish(move |host| match turned {
            true => host.sized_part("fold").into_any_element(),
            false => host.part("fold").into_any_element(),
        });
    if 0. < openness && openness < 1. {
        outer = outer.style("grid-template-rows", format!("{openness}fr"));
    }
    outer.child(inner).into_any_element()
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

    fn again(&mut self, _: &mut (), _: ()) -> bool {
        true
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
            false,
            self.children,
            None,
            self.style,
            window,
            cx,
        )
    }
}

type Make = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// What shows while `open`, opening and folding away as a fold does, with no trigger of its own. The web keeps what it
/// last showed as it folds; here the consumer goes on drawing it until it has folded away.
#[derive(IntoElement)]
pub struct Unfold {
    id: ElementId,
    open: bool,
    children: Vec<AnyElement>,
    made: Option<Make>,
    style: StyleRefinement,
}

impl Unfold {
    pub fn new(id: impl Into<ElementId>, open: bool) -> Unfold {
        Unfold {
            id: id.into(),
            open,
            children: Vec::new(),
            made: None,
            style: StyleRefinement::default(),
        }
    }

    /// Holds what `make` makes, after any child given, and only while any of it shows: folded away, it isn't made, and what it
    /// kept goes. For what is much, and nobody's to come back to.
    pub fn made(
        mut self,
        make: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Unfold {
        self.made = Some(Box::new(make));
        self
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
            true,
            self.children,
            self.made,
            self.style,
            window,
            cx,
        )
    }
}

/// The chevron that says a row opens: it turns half a turn when open, over `--fold`, its disclosure's state unless told.
///
/// It is `<Icon className={s.caret} />`: its ink is the module's. Its turn (`.caretOpen`'s `transform: rotate()`) is
/// drawn here, as the engine draws none. Still, it is the icon's own picture, pointing down or up, as the web's
/// rotated layer lands pixel for pixel on the drawing turned over. While it turns, it is the same drawing as GPUI's
/// SVG, rotated about its middle.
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
        let rest = if open { 1. } else { 0. };
        let turned = match cx.reduce_motion() {
            true => rest,
            false => eased_number_over(
                (id, "turn"),
                rest,
                tokens::FOLD,
                tokens::EASE_FOLD,
                window,
                cx,
            ),
        };
        el(&STYLES, "caret")
            .tag("svg")
            .refine(&self.style)
            .styling(Chevron {
                turned,
                style: StyleRefinement::default(),
            })
    }
}

/// The caret's drawing, `turned` of its half turn, in the style its class gives it.
#[derive(IntoElement)]
struct Chevron {
    turned: f32,
    style: StyleRefinement,
}

impl Styled for Chevron {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Chevron {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // Named for the motion capture with how far it is turned, as the web's reads its `rotate`: a turn that ends.
        let turning = Looped {
            rotate: Some(180. * self.turned),
            settles: true,
            ..Looped::default()
        };
        if self.turned <= 0. || self.turned >= 1. {
            let mut caret = Icon::new(if self.turned >= 1. {
                IconName::ChevronU
            } else {
                IconName::ChevronD
            })
            .size(CARET);
            caret.style().refine(&self.style);
            return caret
                .into_element()
                .looping_part("caret", turning)
                .into_any_element();
        }
        let mut caret = svg()
            .flex_none()
            .size(px(CARET))
            .data(drawing(IconName::ChevronD.file(), CARET).as_bytes())
            .with_transformation(Transformation::rotate(radians(PI * self.turned)));
        caret.style().refine(&self.style);
        caret.looping_part("caret", turning).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use althar_tokens as tokens;

    use super::STYLES;
    use crate::css::{
        Display, Media, Vars,
        resolve::{resolve, root},
        tree::{Node, Tree},
    };

    /// The fold's and its inner's styles, shut or open, as the engine resolves the module for them.
    fn styles(open: bool) -> (std::rc::Rc<crate::css::Css>, std::rc::Rc<crate::css::Css>) {
        let media = Media::desktop(tokens::Theme::light(), (1280., 800.));
        let mut tree = Tree::default();
        let top = tree.add(None, root());
        let (css, vars) = resolve(&tree, top, None, &Vars::default(), &media, false);
        tree.settle(top, &css, vars.clone());
        let mut fold = Node::new("div");
        fold.class(STYLES.sheet(), "fold");
        fold.attrs.push((
            "data-state".into(),
            if open { "open" } else { "closed" }.into(),
        ));
        let fold = tree.add(Some(top), fold);
        let (outer, vars) = resolve(&tree, fold, None, &vars, &media, false);
        tree.settle(fold, &outer, vars.clone());
        let mut inner = Node::new("div");
        inner.class(STYLES.sheet(), "inner");
        inner.class(STYLES.sheet(), "bleed");
        let inner = tree.add(Some(fold), inner);
        (outer, resolve(&tree, inner, None, &vars, &media, false).0)
    }

    /// The engine reads everything the module says of a fold: nothing of it is left to write again here.
    #[test]
    fn the_module_is_read_whole() {
        for open in [false, true] {
            let (outer, inner) = styles(open);
            assert_eq!(outer.display, Some(Display::Grid));
            assert!(outer.unread.is_empty(), "{:?}", outer.unread);
            assert!(inner.unread.is_empty(), "{:?}", inner.unread);
        }
    }

    /// Shut, what it holds is clear, 6 px up and hidden; open, it is whole and where it lies. It fades in over
    /// `--enter`, 60 ms late, and out over `--exit` at once.
    #[test]
    fn its_inner_fades_and_settles() {
        let (_, shut) = styles(false);
        assert_eq!(shut.opacity, Some(0.));
        assert_eq!(shut.extra.visible, Some(false));
        let (_, open) = styles(true);
        assert_eq!(open.opacity, Some(1.));
        assert_eq!(open.extra.visible, Some(true));
        let fade = |css: &crate::css::Css| {
            let transitions = css.extra.transitions.as_deref().unwrap_or_default();
            let fade = transitions
                .iter()
                .find(|spec| &*spec.property == "opacity")
                .expect("its opacity eases");
            (fade.duration, (fade.delay.as_secs_f32() * 1000.).round())
        };
        assert_eq!(fade(&shut), (tokens::EXIT, 0.));
        assert_eq!(fade(&open), (tokens::ENTER, 60.));
    }
}

#[cfg(all(test, feature = "test-support"))]
mod kept {
    use std::time::Duration;

    use althar_tokens as tokens;
    use gpui_kit::{
        InteractiveElement as _, IntoElement, ParentElement, Role, StatefulInteractiveElement as _,
        Styled as _, VisualTestContext, accesskit, div, px,
    };

    use super::{Caret, Disclosure, DisclosureTrigger, Fold, Unfold};
    use crate::harness::{after, app, click, nodes, open};
    use crate::{
        observe::Observe as _,
        primitives::{Button, Field},
    };

    fn node(role: accesskit::Role, cx: &mut VisualTestContext) -> Option<crate::observe::Node> {
        nodes(cx).into_iter().find(|node| node.node.role() == role)
    }

    /// The part named `name`, as the motion capture reads it.
    fn part(name: &str, cx: &mut VisualTestContext) -> Option<crate::observe::Part> {
        cx.update(|window, _| crate::observe::parts(window))
            .into_iter()
            .find(|part| part.name == name)
    }

    /// A link 20 px tall, as a fold's story holds one.
    fn link() -> impl IntoElement {
        div()
            .id("link")
            .role(Role::Link)
            .h(px(20.))
            .w(px(120.))
            .observe()
    }

    /// The story's play (`Opening`): shut, its trigger says so and what it holds isn't there; pressed, it says it is
    /// open, and what it holds is reachable once it has eased in.
    #[test]
    fn opening_it_eases_the_content_in() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Disclosure::new("worked")
                .child(DisclosureTrigger::new(Button::new("toggle", "Worked for")))
                .child(Fold::new().child(link()))
                .into_any_element()
        });
        let trigger = node(accesskit::Role::Button, cx).expect("its trigger");
        assert_eq!(trigger.node.is_expanded(), Some(false));
        assert!(node(accesskit::Role::Link, cx).is_none());
        click(trigger.bounds.center(), cx);
        after(Duration::ZERO, cx);
        assert_eq!(
            node(accesskit::Role::Button, cx).and_then(|button| button.node.is_expanded()),
            Some(true)
        );
        after(Duration::from_secs(1), cx);
        after(Duration::from_secs(1), cx);
        let link = node(accesskit::Role::Link, cx).expect("what it holds");
        assert!(link.visible);
        assert_eq!(link.opacity, 1.);
    }

    /// Its parts are named for the motion capture as the web names them, by their classes: shut, the fold has no
    /// height and its inner is clear, 6 px up; open, the fold is as tall as what it holds at once, as Radix leaves the
    /// web's, and its inner settles and fades in.
    #[test]
    fn its_parts_are_named_as_its_classes() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Disclosure::new("worked")
                .child(DisclosureTrigger::new(Button::new("toggle", "Worked for")))
                .child(Caret::new())
                .child(Fold::new().child(link()))
                .into_any_element()
        });
        let shut = part("fold", cx).expect("the fold");
        assert_eq!(shut.bounds.size.height, px(0.));
        let inner = part("inner", cx).expect("its inner");
        assert_eq!(inner.opacity, 0.);
        assert_eq!(inner.bounds.size.height, px(0.));
        assert_eq!(inner.bounds.origin.y, shut.bounds.origin.y - px(6.));
        // It bleeds 8 px past the column on each side.
        assert_eq!(inner.bounds.origin.x, shut.bounds.origin.x - px(8.));
        assert_eq!(inner.bounds.size.width, shut.bounds.size.width + px(16.));
        assert!(part("caret", cx).is_some());

        let trigger = node(accesskit::Role::Button, cx).expect("its trigger");
        click(trigger.bounds.center(), cx);
        after(Duration::ZERO, cx);
        let fold = part("fold", cx).expect("the fold");
        assert_eq!(fold.bounds.size.height, px(20.));
        let inner = part("inner", cx).expect("its inner");
        assert_eq!(inner.opacity, 0.);
        after(tokens::FOLD / 2, cx);
        let inner = part("inner", cx).expect("its inner");
        let lifted = fold.bounds.origin.y - inner.bounds.origin.y;
        assert!(px(0.) < lifted && lifted < px(6.), "{lifted:?}");
        assert!(0. < inner.opacity, "{}", inner.opacity);
        assert!(
            part("caret", cx).is_some_and(|caret| caret.looped.is_some()),
            "the caret says how far it is turned"
        );
        after(Duration::from_secs(1), cx);
        after(Duration::from_secs(1), cx);
        let inner = part("inner", cx).expect("its inner");
        assert_eq!(inner.opacity, 1.);
        assert_eq!(inner.bounds.origin.y, fold.bounds.origin.y);
        let turned = part("caret", cx).and_then(|caret| caret.looped);
        assert_eq!(turned.and_then(|looped| looped.rotate), Some(180.));
    }

    /// A consumer's rule fades the caret (a tool's, until its row is pointed at): it is as faded as that says, turned or
    /// turning.
    #[test]
    fn a_caret_takes_its_consumers_opacity() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            crate::css::El::new()
                .tag("svg")
                .style("opacity", "0.4")
                .styling(Caret::new())
                .into_any_element()
        });
        let caret = part("caret", cx).expect("the caret");
        assert_eq!((caret.painted, caret.opacity), (true, 0.4));
    }

    /// An `Unfold` is a plain element on the web, whose row eases: part way, it is part of its height.
    #[test]
    fn an_unfold_eases_its_height() {
        let mut app = app();
        let shown = std::rc::Rc::new(std::cell::Cell::new(false));
        let cx = open(&mut app, {
            let shown = shown.clone();
            move |_, _| {
                div()
                    .w(px(200.))
                    .child(Unfold::new("more", shown.get()).child(link()))
                    .into_any_element()
            }
        });
        assert_eq!(
            part("fold", cx).map(|fold| fold.bounds.size.height),
            Some(px(0.))
        );
        assert!(node(accesskit::Role::Link, cx).is_none());
        shown.set(true);
        after(Duration::ZERO, cx);
        after(tokens::FOLD / 2, cx);
        let height = part("fold", cx).expect("the fold").bounds.size.height;
        assert!(px(0.) < height && height < px(20.), "{height:?}");
        after(Duration::from_secs(1), cx);
        after(Duration::from_secs(1), cx);
        assert_eq!(
            part("fold", cx).map(|fold| fold.bounds.size.height),
            Some(px(20.))
        );
        assert!(node(accesskit::Role::Link, cx).is_some());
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
