//! The ARIA states a part says that GPUI's divs can't: `aria-disabled`, `aria-busy`, `aria-live`, `aria-haspopup`,
//! `aria-current` and the rest a screen reader reads from the web kit's elements. [`AriaExt::aria`] wraps a part's root
//! without adding a layout node, a hitbox or a node of its own, and only writes these on the node GPUI builds for it,
//! as gpui-base's `a11y_disabled` writes disabled. It can be called anywhere in the part's chain, which goes on as it
//! was; `.observe()` comes after it, to record what it wrote.

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, FocusHandle, GlobalElementId, InspectorElementId,
    InteractiveElement, Interactivity, IntoElement, LayoutId, ParentElement, Pixels, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, div,
    prelude::FluentBuilder as _,
};

use crate::observe::Observe as _;

pub use gpui_kit::accesskit::{AriaCurrent, HasPopup, Live};

/// What a part says of itself beyond its role, name and the states GPUI's divs set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aria {
    /// `aria-disabled` (or a native control's `disabled`): it's there, but nothing it does can be done.
    pub disabled: bool,
    /// `aria-busy`.
    pub busy: bool,
    pub required: bool,
    pub read_only: bool,
    /// `aria-invalid`.
    pub invalid: bool,
    /// `aria-modal`.
    pub modal: bool,
    /// It covers the page, as Radix's modal parts do: nothing under it is read while it is open. The web hides the page
    /// and says nothing on the part, so this is no `aria-modal`.
    pub covers: bool,
    /// The option the field over its list is on (`aria-activedescendant`): what is read as the field's keys move.
    pub active: bool,
    /// `aria-live`, or what a role implies (a status is polite, an alert assertive).
    pub live: Option<Live>,
    pub has_popup: Option<HasPopup>,
    pub current: Option<AriaCurrent>,
    /// `rowspan` and `colspan`: how many rows and columns of its table a cell stands in.
    pub row_span: Option<usize>,
    pub column_span: Option<usize>,
}

/// A part's root with what it says of itself written on its node: see [`AriaExt::aria`].
pub struct WithAria<E> {
    inner: E,
    aria: Aria,
    focus: Option<FocusHandle>,
}

impl<E> WithAria<E> {
    /// It has the focus where `focus` does, for a screen reader: a field round the input that takes the keys.
    pub fn focused_by(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }
}

pub trait AriaExt: Sized {
    /// Writes `aria` on the node GPUI builds for this part.
    fn aria(self, aria: Aria) -> WithAria<Self> {
        if aria.covers {
            crate::observe::say_modal();
        }
        WithAria {
            inner: self,
            aria,
            focus: None,
        }
    }
}

impl<E: Element + InteractiveElement> AriaExt for E {}

/// What a live region (`<span aria-live="polite">`) says, for a screen reader alone: nothing of it is painted, and it
/// takes no room. It stands in what holds it from the start, empty, so the words that come are a change, which is what
/// is read out. A web's region has no role; a node here needs one to be there at all, so it is a label of its words.
pub fn says(id: impl Into<ElementId>, words: impl Into<SharedString>) -> impl IntoElement {
    let words = words.into();
    div()
        .id(id)
        .absolute()
        .size_0()
        .role(Role::Label)
        .when(!words.is_empty(), |region| region.aria_value(words))
        .aria(Aria {
            live: Some(Live::Polite),
            ..Aria::default()
        })
        .observe()
}

impl<E: InteractiveElement> InteractiveElement for WithAria<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

// The part goes on being built as it was, wherever in its chain `aria` is called.
impl<E: StatefulInteractiveElement> StatefulInteractiveElement for WithAria<E> {}

impl<E: Styled> Styled for WithAria<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl<E: ParentElement> ParentElement for WithAria<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements);
    }
}

impl<E: Element> Element for WithAria<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.inner.id()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.inner.source_location()
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.inner.request_layout(id, inspector, window, cx)
    }

    fn again(
        &mut self,
        layout: &mut Self::RequestLayoutState,
        prepaint: Self::PrepaintState,
    ) -> bool {
        self.inner.again(layout, prepaint)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if self.aria.covers {
            window.accessibility_modal();
        }
        if self.aria.active {
            window.accessibility_option();
        }
        if let Some(focus) = &self.focus {
            window.accessibility_focus(focus);
        }
        self.inner
            .prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner
            .paint(id, inspector, bounds, layout, prepaint, window, cx)
    }

    /// What is live is a node, of no role where the part has none: what it holds is announced for what is round it, and
    /// round it there would be nothing.
    fn a11y_role(&self) -> Option<Role> {
        let live = self.aria.live.filter(|live| *live != Live::Off);
        (self.inner.a11y_role()).or_else(|| live.map(|_| Role::GenericContainer))
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.inner.write_a11y_info(node);
        let aria = &self.aria;
        if aria.disabled {
            node.set_disabled();
            node.remove_action(accesskit::Action::Click);
        }
        if aria.busy {
            node.set_busy();
        }
        if aria.required {
            node.set_required();
        }
        if aria.read_only {
            node.set_read_only();
        }
        if aria.invalid {
            node.set_invalid(accesskit::Invalid::True);
        }
        if aria.modal {
            node.set_modal();
        }
        if let Some(live) = aria.live {
            node.set_live(live);
        }
        if let Some(popup) = aria.has_popup {
            node.set_has_popup(popup);
        }
        if let Some(current) = aria.current {
            node.set_aria_current(current);
        }
        if let Some(rows) = aria.row_span {
            node.set_row_span(rows);
        }
        if let Some(columns) = aria.column_span {
            node.set_column_span(columns);
        }
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut gpui_kit::A11ySubtreeBuilder,
    ) {
        self.inner.a11y_synthetic_children(prepaint, builder);
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{VisualTestContext, accesskit::Live};

    use crate::{
        css::El,
        harness::{app, frame, open},
    };

    use super::*;

    /// What is live is in the tree with what it holds, whether it has a role or not: a status says it is by its role, and a
    /// part with none by what is said on it.
    #[test]
    fn what_is_live_is_a_node_for_what_it_holds() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .child(El::new().live("region").text("Two found"))
                .child(
                    El::new()
                        .on(div().id("status").role(Role::Status))
                        .text("Saving"),
                )
                .child(
                    El::new()
                        .on(div().id("alert").role(Role::Alert))
                        .text("It failed"),
                )
                .into_any_element()
        });
        frame(cx);
        let heard = |words: &str, cx: &mut VisualTestContext| {
            let tree = cx.update(|window, cx| window.read_accessibility_tree(cx));
            let nodes = tree.expect("the tree").nodes;
            let (said, _) = (nodes.iter())
                .find(|(_, node)| node.value() == Some(words))
                .unwrap_or_else(|| panic!("{words} is read"));
            (nodes.iter())
                .find(|(_, node)| node.children().contains(said))
                .and_then(|(_, node)| node.live())
        };
        assert_eq!(heard("Two found", cx), Some(Live::Polite));
        assert_eq!(heard("Saving", cx), Some(Live::Polite));
        assert_eq!(heard("It failed", cx), Some(Live::Assertive));
    }
}
