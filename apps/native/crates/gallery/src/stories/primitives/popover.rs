//! `primitives/Popover`: `<Popover trigger label placement? align? width? padded? defaultOpen?>{children}</Popover>`,
//! and the trigger any of the overlays opens from ([`opener`]).

use althar_kit::primitives::{
    Button, ButtonProps, IconButton, IconButtonProps, OpenWith, Opener, Popover, PopoverProps,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window, div};

use crate::tree::{Props, Registry, SlotNode};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Popover/Popover.tsx", "Popover", popover);
}

/// What opens an overlay, from the node `key` holds: the kit's Button and IconButton made here, so they take what the
/// overlay gives what opens it (`aria-expanded`, `aria-haspopup`, its focus); anything else drawn as it is.
pub(crate) fn opener(props: &Props, key: &str) -> OpenWith {
    let Some(node) = props.nodes(key).into_iter().next() else {
        return OpenWith(Box::new(|_| (div().into_any_element(), false)));
    };
    if node.is("src/primitives/Button/Button.tsx", "Button")
        && let Some(props) = node.props()
    {
        let mut button =
            Button::new(props.id(), props.text("children")).props(props.de::<ButtonProps>());
        // What its words run on into: an element among its children (`Effort: High <Icon …/>`).
        for child in props.nodes("children") {
            if child.element().is_some() {
                button = button.inline(child);
            }
        }
        if let Some(on_click) = props.handler("onClick") {
            button = button.on_click(on_click.listener());
        }
        return OpenWith(Box::new(move |opening| button.opening(opening)));
    }
    if node.is("src/primitives/IconButton/IconButton.tsx", "IconButton")
        && let Some(props) = node.props()
    {
        let mut button = IconButton::from_props(props.id(), props.de::<IconButtonProps>());
        if let Some(on_click) = props.handler("onClick") {
            button = button.on_click(on_click.listener());
        }
        return OpenWith(Box::new(move |opening| button.opening(opening)));
    }
    // A story's own element takes what the overlay gives it on itself, as Radix's `asChild` child does.
    let slot = SlotNode(node);
    OpenWith(Box::new(move |opening| slot.opening(opening)))
}

fn popover(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut popover = Popover::new(props.id(), opener(props, "trigger"), props.text("label"))
        .props(props.de::<PopoverProps>());
    if let Some(on) = props.handler("onOpenChange") {
        popover = popover.on_open_change(move |open, _, _| on.call([open]));
    }
    popover.children(props.children()).into_any_element()
}
