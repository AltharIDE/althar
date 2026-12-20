//! `primitives/SplitButton`: `<SplitButton moreLabel menu variant? size? busy? disabled? onClick>{words}</SplitButton>`.
//! The story's `menu` is a function of what opens it; the gallery draws its chevron alone, as the stories' menus stay
//! shut.

use althar_kit::primitives::{ButtonProps, Menu, SplitButton, SplitButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/SplitButton/SplitButton.tsx",
        "SplitButton",
        split_button,
    );
}

fn split_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut button = SplitButton::new(props.id(), props.text("children"), props.text("moreLabel"))
        .props(SplitButtonProps {
            // Read alone: the story's `menu` is a function, which the button's props can't hold.
            button: props.de::<ButtonProps>(),
            more_label: props.text("moreLabel"),
        });
    if let Some(on) = props.handler("onClick") {
        button = button.on_click(on.listener());
    }
    // The story's menu, a function of the chevron, is drawn as a menu of nothing: the chevron opens it, and says so.
    let (menu, label) = ((props.id(), "menu"), props.text("moreLabel"));
    button
        .menu(move |chevron| Menu::new(menu, chevron, label).into_any_element())
        .into_any_element()
}
