//! A pointer or focus state shown without a pointer or a keyboard, as storybook-addon-pseudo-states shows one on the
//! web: a `States` cell named hover, focus or pressed (`packages/ui/src/storybook/States.tsx`), or a story's
//! `parameters.pseudo` (`hover: ["[data-force='hover'] li:first-child button"]`), forces the state on the parts its
//! selectors pick.
//!
//! What forces states (the gallery) puts a [`Forcer`] around what it draws: [`scope`] around an element, for every
//! part made while it is laid out and prepainted, or [`within`] around what is made at once. An interactive part asks
//! what is forced on it, once as it is made ([`take`], in `new` or in its `render`), saying what it is ([`Kind`]: its
//! tag, its role and any attribute a selector names), so a selector's last compound (`button`, `a`, `[role=tab]`,
//! `[aria-label="Close the window"]`, `:first-child`) can pick it among the parts made. Outside the gallery nothing
//! forces anything, and `take` answers so at once.
//!
//! A part shows a forced state with the same code as the real one, so its forced look is its hovered (focused,
//! pressed) look and can't drift from it:
//!
//! ```ignore
//! let forced = forced::take(Kind::new("button").attr("aria-label", &label));
//! div()
//!     .when(forced.hover, |part| part.bg(hover))
//!     .hover(|style| style.bg(hover))
//! ```
//!
//! or, for a control of the kit, `Pointer::read(id, focus, forced, …)` ([`crate::control`]), whose `hovered`, `held`
//! and `focus_visible` are the pointer's and the keyboard's or the forced ones.

use std::{
    cell::{Cell, RefCell},
    hash::{DefaultHasher, Hash as _, Hasher as _},
    rc::Rc,
};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

/// What is forced on a part: each state as if the pointer or the keyboard had put it there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Forced {
    /// `:hover`.
    pub hover: bool,
    /// `:focus`.
    pub focus: bool,
    /// `:focus-visible`: focused from the keyboard, so its ring shows.
    pub focus_visible: bool,
    /// `:focus-within`: something inside it is focused.
    pub focus_within: bool,
    /// `:active`: pressed.
    pub pressed: bool,
}

impl Forced {
    /// Nothing forced.
    pub const NONE: Forced = Forced {
        hover: false,
        focus: false,
        focus_visible: false,
        focus_within: false,
        pressed: false,
    };
    /// A `States` cell named hover.
    pub const HOVER: Forced = Forced {
        hover: true,
        ..Forced::NONE
    };
    /// A `States` cell named focus: `:focus` and `:focus-visible` both, as the web's grid forces them.
    pub const FOCUS: Forced = Forced {
        focus: true,
        focus_visible: true,
        ..Forced::NONE
    };
    /// A `States` cell named pressed.
    pub const PRESSED: Forced = Forced {
        pressed: true,
        ..Forced::NONE
    };

    /// Whether anything is forced.
    pub fn any(self) -> bool {
        self != Forced::NONE
    }

    /// What either forces.
    pub fn or(self, other: Forced) -> Forced {
        Forced {
            hover: self.hover || other.hover,
            focus: self.focus || other.focus,
            focus_visible: self.focus_visible || other.focus_visible,
            focus_within: self.focus_within || other.focus_within,
            pressed: self.pressed || other.pressed,
        }
    }
}

/// What a part is, as a selector reads it: the tag the web's part renders (`button`, `a`, `input`, `li`, `article`),
/// its role where it has one, and the attributes a story's selector may name (`aria-label`, `aria-checked`, `type`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kind<'a> {
    tag: &'a str,
    role: Option<&'a str>,
    attrs: Vec<(&'a str, &'a str)>,
}

impl<'a> Kind<'a> {
    /// A part that renders this tag on the web.
    pub fn new(tag: &'a str) -> Kind<'a> {
        Kind {
            tag,
            role: None,
            attrs: Vec::new(),
        }
    }

    /// Its `role`, as the web's part sets it.
    pub fn role(mut self, role: &'a str) -> Kind<'a> {
        self.role = Some(role);
        self
    }

    /// An attribute the web's part has: `.attr("aria-checked", "true")`, `.attr("type", "submit")`; an attribute
    /// that is only there or not (`aria-expanded`, `checked`) with any value.
    pub fn attr(mut self, name: &'a str, value: &'a str) -> Kind<'a> {
        self.attrs.push((name, value));
        self
    }

    pub fn tag(&self) -> &'a str {
        self.tag
    }

    /// An attribute's value, `role` among them; `None` where the part hasn't it.
    pub fn get(&self, name: &str) -> Option<&'a str> {
        match name {
            "role" => self.role,
            _ => self
                .attrs
                .iter()
                .find(|(own, _)| *own == name)
                .map(|(_, value)| *value),
        }
    }
}

/// What forces states on the parts made where it is put: the gallery's reading of a cell's or a story's selectors.
pub trait Forcer {
    /// What is forced on the part `kind`, made now; called once for each part, in the order they are made.
    fn take(&self, kind: &Kind) -> Forced;

    /// What is forced on the element of the CSS engine that is `kept` from one frame to the next, where the forcer
    /// knows its elements: a selector read whole picks elements, not parts by what they say they are.
    fn on(&self, kept: u64) -> Forced {
        let _ = kept;
        Forced::NONE
    }

    /// The same of a control its component draws, where that is asked ([`on_control`]).
    fn on_control(&self, kept: u64) -> Forced {
        self.on(kept)
    }
}

/// Forces the same states on every part: for a test that draws a part as forced.
impl Forcer for Forced {
    fn take(&self, _: &Kind) -> Forced {
        *self
    }
}

thread_local! {
    /// What forces states on the parts being made, the innermost last.
    static FORCERS: RefCell<Vec<Rc<dyn Forcer>>> = const { RefCell::new(Vec::new()) };
}

/// Whether anything forces states where this is made.
pub(crate) fn any() -> bool {
    FORCERS.with(|forcers| !forcers.borrow().is_empty())
}

/// What is forced on an element of the CSS engine, by what it is from one frame to the next.
pub(crate) fn on(kept: u64) -> Forced {
    let forcers = FORCERS.with(|forcers| forcers.borrow().clone());
    (forcers.iter()).fold(Forced::NONE, |forced, forcer| forced.or(forcer.on(kept)))
}

/// What `id` is from one frame to the next, as [`on`] knows an element by it.
pub(crate) fn kept(id: &ElementId) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

/// What is forced on the control `id` as the element it is drawn as, for what of its look its component works out.
pub fn on_control(id: &ElementId) -> Forced {
    match any() {
        true => {
            let (id, forcers) = (kept(id), FORCERS.with(|forcers| forcers.borrow().clone()));
            (forcers.iter()).fold(Forced::NONE, |forced, forcer| {
                forced.or(forcer.on_control(id))
            })
        }
        false => Forced::NONE,
    }
}

/// Forces an element's states on the control a component draws for it (`<IconButton className={s.close} />`): the
/// first that asks, as what else is in it is no such element.
struct Stood {
    forced: Forced,
    control: Cell<Option<u64>>,
}

impl Forcer for Stood {
    fn take(&self, _: &Kind) -> Forced {
        Forced::NONE
    }

    fn on_control(&self, kept: u64) -> Forced {
        let control = self.control.get().unwrap_or(kept);
        self.control.set(Some(control));
        match control == kept {
            true => self.forced,
            false => Forced::NONE,
        }
    }
}

/// `component`, drawn as an element with `forced` on it.
pub(crate) fn stood(forced: Forced, component: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
    let control = Cell::new(None);
    scope(Rc::new(Stood { forced, control }), component).into_any_element()
}

/// What is forced on the part being made, as what forces states around it picks it: nothing, outside the gallery.
/// Call it once for each part as it is made, in `new` or in `render`.
pub fn take(kind: Kind) -> Forced {
    let forcers = FORCERS.with(|forcers| {
        let forcers = forcers.borrow();
        (!forcers.is_empty()).then(|| forcers.clone())
    });
    match forcers {
        None => Forced::NONE,
        Some(forcers) => forcers
            .iter()
            .fold(Forced::NONE, |forced, forcer| forced.or(forcer.take(&kind))),
    }
}

/// Makes what `make` makes with `forcer` forcing states on its parts, inside any forcing already.
pub fn within<R>(forcer: Rc<dyn Forcer>, make: impl FnOnce() -> R) -> R {
    /// Takes the forcer off again however `make` ends.
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            FORCERS.with(|forcers| forcers.borrow_mut().pop());
        }
    }
    FORCERS.with(|forcers| forcers.borrow_mut().push(forcer));
    let _off = Off;
    make()
}

/// Makes what `make` makes with nothing forcing states on its parts: what a portal holds, which the web's forcing
/// doesn't reach, as it forces states only on what is in the story's root.
pub fn outside<R>(make: impl FnOnce() -> R) -> R {
    /// Puts the forcers back however `make` ends.
    struct Back(Vec<Rc<dyn Forcer>>);
    impl Drop for Back {
        fn drop(&mut self) {
            let forcers = std::mem::take(&mut self.0);
            FORCERS.with(|kept| *kept.borrow_mut() = forcers);
        }
    }
    let _back = Back(FORCERS.with(|forcers| std::mem::take(&mut *forcers.borrow_mut())));
    make()
}

/// `child`, with `forcer` forcing states on every part made in it: a part is made as its parent renders, which is
/// while the parent is laid out (or, in a list, prepainted), so the forcer is put around both.
pub fn scope(forcer: Rc<dyn Forcer>, child: impl IntoElement) -> Scoped {
    Scoped {
        forcer,
        child: child.into_any_element(),
    }
}

/// An element whose parts are made with a forcer around them. See [`scope`].
pub struct Scoped {
    forcer: Rc<dyn Forcer>,
    child: AnyElement,
}

impl Element for Scoped {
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
        let child = &mut self.child;
        (
            within(self.forcer.clone(), || child.request_layout(window, cx)),
            (),
        )
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        within(self.forcer.clone(), || child.prepaint(window, cx));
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

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::{Forced, Forcer, Kind, Stood, on, on_control, take, within};

    /// Hovers the first button it is asked about.
    struct FirstButton(Cell<bool>);

    impl Forcer for FirstButton {
        fn take(&self, kind: &Kind) -> Forced {
            match kind.tag() == "button" && !self.0.replace(true) {
                true => Forced::HOVER,
                false => Forced::NONE,
            }
        }
    }

    #[test]
    fn nothing_is_forced_outside_a_forcer() {
        assert_eq!(take(Kind::new("button")), Forced::NONE);
    }

    #[test]
    fn a_forcer_picks_parts_by_what_they_are() {
        let forcer = Rc::new(FirstButton(Cell::new(false)));
        let taken = within(forcer, || {
            [
                take(Kind::new("a")),
                take(Kind::new("button")),
                take(Kind::new("button")),
            ]
        });
        assert_eq!(taken, [Forced::NONE, Forced::HOVER, Forced::NONE]);
        // Nothing is left forced after it.
        assert_eq!(take(Kind::new("button")), Forced::NONE);
    }

    /// The control a component draws for an element is in its states, however often it asks; what else is in it isn't.
    #[test]
    fn an_elements_states_are_the_control_drawn_for_it() {
        let stood = Rc::new(Stood {
            forced: Forced::HOVER,
            control: Cell::new(None),
        });
        let asked = within(stood, || {
            [
                on(1),
                on_control(&"close".into()),
                on_control(&"tip".into()),
                on_control(&"close".into()),
            ]
        });
        let (none, hover) = (Forced::NONE, Forced::HOVER);
        assert_eq!(asked, [none, hover, none, hover]);
    }

    /// What a portal holds is outside every forcer, and the forcers are there again after it.
    #[test]
    fn nothing_is_forced_outside_the_story() {
        let taken = within(Rc::new(Forced::HOVER), || {
            (
                super::outside(|| take(Kind::new("button"))),
                take(Kind::new("button")),
            )
        });
        assert_eq!(taken, (Forced::NONE, Forced::HOVER));
    }

    #[test]
    fn forcers_inside_each_other_force_both() {
        let taken = within(Rc::new(Forced::FOCUS), || {
            within(Rc::new(Forced::PRESSED), || take(Kind::new("button")))
        });
        assert_eq!(taken, Forced::FOCUS.or(Forced::PRESSED));
    }

    #[test]
    fn a_kind_reads_its_role_as_an_attribute() {
        let kind = Kind::new("button")
            .role("tab")
            .attr("aria-selected", "true");
        assert_eq!(kind.get("role"), Some("tab"));
        assert_eq!(kind.get("aria-selected"), Some("true"));
        assert_eq!(kind.get("aria-label"), None);
    }
}
