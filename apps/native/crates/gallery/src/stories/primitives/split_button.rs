//! `primitives/SplitButton`: `<SplitButton moreLabel menu variant? size? busy? disabled? onClick>{words}</SplitButton>`.
//! The story's `menu` is a function of what opens it: the stories' `Models`, drawn here round the chevron.

use althar_kit::primitives::{
    Align, ButtonProps, Menu, MenuProps, MenuRadioGroup, MenuRadioItem, SplitButton,
    SplitButtonProps,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/SplitButton/SplitButton.tsx",
        "SplitButton",
        split_button,
    );
}

fn split_button(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut button = SplitButton::new(props.id(), props.text("children"), props.text("moreLabel"))
        .props(SplitButtonProps {
            // Read alone: the story's `menu` is a function, which the button's props can't hold.
            button: props.de::<ButtonProps>(),
            more_label: props.text("moreLabel"),
        });
    if let Some(on) = props.handler("onClick") {
        button = button.on_click(on.listener());
    }
    // The stories' `menu`, a function of the chevron, is their `Models`: the models to carry on with, the one chosen
    // kept as its `useState` keeps it.
    let menu = (props.id(), "menu");
    let model = window.use_keyed_state((props.id(), "model"), cx, |_, _| {
        SharedString::from(MODELS[0])
    });
    let now = model.read(cx).clone();
    button
        .menu(move |chevron| {
            let radios = MenuRadioGroup::new("Continue with", now)
                .on_change(move |value, window, cx| {
                    model.update(cx, |model, _| *model = value);
                    window.refresh();
                })
                .children(MODELS.map(|each| MenuRadioItem::new(each, each).into_any_element()));
            Menu::new(menu, chevron, "Continue with")
                .props(MenuProps {
                    label: "Continue with".into(),
                    align: Align::End,
                    width: Some(240.),
                    ..MenuProps::default()
                })
                .child(radios)
                .into_any_element()
        })
        .into_any_element()
}

const MODELS: [&str; 3] = ["Opus 4.1", "GPT-5", "Gemini 2.5 Pro"];
