//! `primitives/Button`: a press with words on it.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, IntoElement, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    aria::{Aria, AriaExt, HasPopup},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Kbd, Spinner, SpinnerSize, SpinnerTone,
        dialog::submit_form,
        handlers::Then,
        pressable::{ClickHandler, Pressable},
    },
    slot::{Slottable, Slotted},
    theme::{ActiveTheme as _, colour, wash},
};

static STYLES: Module = Module::new("primitives/Button/Button.module.css");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonVariant {
    /// Raised paper.
    #[default]
    Default,
    /// Violet, and only for answering something that waits on a person.
    Signal,
    /// Text only, for the lesser choice beside another.
    Quiet,
    /// Raised paper in red words, for the one press that ends or throws something away.
    Danger,
    /// Solid ink, for the one press a page asks for where nothing waits on a person.
    Ink,
}

impl ButtonVariant {
    /// Its class in the module.
    fn class(self) -> &'static str {
        match self {
            ButtonVariant::Default => "default",
            ButtonVariant::Signal => "signal",
            ButtonVariant::Quiet => "quiet",
            ButtonVariant::Danger => "danger",
            ButtonVariant::Ink => "ink",
        }
    }

    /// Whether it is filled, so what sits on it (a spinner, a keycap) takes its words' colour.
    pub fn filled(self) -> bool {
        matches!(self, ButtonVariant::Signal | ButtonVariant::Ink)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonSize {
    #[default]
    Medium,
    /// Inside a row of a thread or a card, beside 11–12px text.
    Small,
}

/// What a story's JSON gives a button, beside its words and its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ButtonProps {
    pub variant: ButtonVariant,
    pub size: ButtonSize,
    pub icon: Option<IconName>,
    /// An icon after the label, for where it goes: Open task →.
    pub trailing_icon: Option<IconName>,
    /// A shortcut shown after the label.
    pub kbd: Option<SharedString>,
    /// Working on it: stays focusable and says so, but ignores presses.
    pub busy: bool,
    pub disabled: bool,
}

/// A button with words on it: `Button::new("open", "Open task")`. Pressed, it gives under the pointer to
/// `--scale-press` and comes back; its colours ease between rest, hover and pressed over `--fast`. Busy, it shows a
/// spinner in place of its icon, stays focusable and says it's disabled, and ignores presses. Its name is its words,
/// and its shortcut's.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    /// What it shows in place of its words, where they are more than words.
    content: Option<AnyElement>,
    /// What its words run on into, in the same line: an icon the web puts in its label after them.
    inline: Vec<AnyElement>,
    /// The classes a part made of it gives it, as `className` does (a split button's halves).
    classes: Vec<(&'static Module, &'static str)>,
    props: ButtonProps,
    on_click: Option<ClickHandler>,
    aria_label: Option<SharedString>,
    description: Option<SharedString>,
    title: Option<SharedString>,
    pressed: Option<bool>,
    expanded: Option<bool>,
    has_popup: Option<HasPopup>,
    key_shortcuts: Option<SharedString>,
    tab_index: Option<isize>,
    focus: Option<FocusHandle>,
    /// What the gallery forces on it, taken as it is made.
    forced: Forced,
    /// `aria-disabled` alone ([`Button::aria_disabled`]).
    aria_disabled: bool,
    /// `type="submit"`: pressed, it submits the form it is in.
    submit: bool,
    /// What a part wrapping it puts on it ([`Slottable`]).
    slot: Slotted,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
        Button {
            id: id.into(),
            label: label.into(),
            content: None,
            inline: Vec::new(),
            classes: Vec::new(),
            props: ButtonProps::default(),
            on_click: None,
            aria_label: None,
            description: None,
            title: None,
            pressed: None,
            expanded: None,
            has_popup: None,
            key_shortcuts: None,
            tab_index: None,
            focus: None,
            forced: forced::take(Kind::new("button")),
            aria_disabled: false,
            submit: false,
            slot: Slotted::default(),
            style: StyleRefinement::default(),
        }
    }

    /// Everything a story's JSON gives it at once.
    pub fn props(mut self, props: ButtonProps) -> Button {
        self.props = props;
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Button {
        self.props.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Button {
        self.props.size = size;
        self
    }

    pub fn icon(mut self, icon: IconName) -> Button {
        self.props.icon = Some(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: IconName) -> Button {
        self.props.trailing_icon = Some(icon);
        self
    }

    pub fn kbd(mut self, kbd: impl Into<SharedString>) -> Button {
        self.props.kbd = Some(kbd.into());
        self
    }

    /// `aria-disabled` and nothing more, as a consumer of the web's passes it (a way under way on a card, a Ship
    /// that is going): it reads as one that can't be pressed and keeps its focus, its look and its presses, which
    /// its consumer answers or doesn't.
    pub fn aria_disabled(mut self, disabled: bool) -> Button {
        self.aria_disabled = disabled;
        self
    }

    pub fn busy(mut self, busy: bool) -> Button {
        self.props.busy = busy;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Button {
        self.props.disabled = disabled;
        self
    }

    /// A class of the module of a part made of it, as a `className` it is given (`.split .main`).
    pub fn class(mut self, module: &'static Module, class: &'static str) -> Button {
        self.classes.push((module, class));
        self
    }

    /// Something its words run on into, in their line (`<Button>Effort: High <Icon …/></Button>`).
    pub fn inline(mut self, element: impl IntoElement) -> Button {
        self.inline.push(element.into_any_element());
        self
    }

    /// What it shows in place of its words: its name is still its words.
    pub fn content(mut self, content: impl IntoElement) -> Button {
        self.content = Some(content.into_any_element());
        self
    }

    /// `type="submit"`: pressed, after its own `on_click`, it submits the form it is in (a [`crate::primitives::Dialog`]
    /// with `on_submit`), as a `<button type="submit">` does. Outside a form it is a button like any other.
    pub fn submit(mut self, submit: bool) -> Button {
        self.submit = submit;
        if submit {
            // what a story forces on `button[type="submit"]`, which `new` couldn't yet say it is
            self.forced = self
                .forced
                .or(forced::take(Kind::new("button").attr("type", "submit")));
        }
        self
    }

    /// Pressed by the pointer, Enter or Space; never while it's busy or disabled.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Button {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// `aria-label`: its name, in place of its words.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Button {
        self.aria_label = Some(label.into());
        self
    }

    /// `aria-keyshortcuts`: the keys that press it from elsewhere.
    pub fn aria_keyshortcuts(mut self, keys: impl Into<SharedString>) -> Button {
        self.key_shortcuts = Some(keys.into());
        self
    }

    /// `aria-describedby`'s words.
    pub fn description(mut self, description: impl Into<SharedString>) -> Button {
        self.description = Some(description.into());
        self
    }

    /// `title`, which a play reads; its words are the [`description`](Button::description)'s too, as Chromium's are.
    pub fn title(mut self, title: impl Into<SharedString>) -> Button {
        self.title = Some(title.into());
        self
    }

    /// `aria-pressed`: a button that stays on or off.
    pub fn pressed(mut self, pressed: bool) -> Button {
        self.pressed = Some(pressed);
        self
    }

    /// `aria-expanded`: what it opens is open.
    pub fn expanded(mut self, expanded: bool) -> Button {
        self.expanded = Some(expanded);
        self
    }

    /// `aria-haspopup`.
    pub fn has_popup(mut self, popup: HasPopup) -> Button {
        self.has_popup = Some(popup);
        self
    }

    /// `tabIndex`.
    pub fn tab_index(mut self, index: isize) -> Button {
        self.tab_index = Some(index);
        self
    }

    /// Focused through the consumer's handle, as a `ref` lets the web focus it.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Button {
        self.focus = Some(focus.clone());
        self
    }

    /// Its accessible name: its `aria-label`, or its words and its shortcut's, as Chromium reads them from what it
    /// holds.
    pub fn name(&self) -> SharedString {
        if let Some(label) = &self.aria_label {
            return label.clone();
        }
        match &self.props.kbd {
            Some(kbd) => format!("{} {kbd}", self.label).into(),
            None => self.label.clone(),
        }
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Put in a slot, as Radix's trigger props itself onto `<Button>`: what the part says goes on the button's own root,
/// and the part's handlers are heard after the button's.
impl Slottable for Button {
    fn slotted(mut self, slotted: Slotted) -> (AnyElement, bool) {
        self.slot = slotted;
        let focusable = !self.props.disabled;
        (self.into_any_element(), focusable)
    }
}

impl RenderOnce for Button {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let mut slot = std::mem::take(&mut self.slot);
        let has_popup = slot.popup.or(self.has_popup);
        let ButtonProps {
            variant,
            size,
            icon,
            trailing_icon,
            ref kbd,
            busy,
            disabled,
        } = self.props;
        let small = size == ButtonSize::Small;
        let aria_disabled = self.aria_disabled;
        let (root, pointer) = Pressable {
            disabled,
            ignores_presses: busy,
            on_click: pressed_then(
                self.on_click.clone(),
                slot.on_click.take(),
                self.submit.then(submit_form).flatten(),
            ),
            focus: self.focus.clone(),
            tab_index: self.tab_index,
            pressed: self.pressed,
            expanded: self.expanded,
            description: self.description.clone(),
            slot,
            ..Pressable::new(id.clone(), self.name(), self.forced)
        }
        .build(window, cx);
        let on_fill = variant.filled();
        // `.button:disabled` fades the button to 0.45 as one picture: its words over its fill, both over the page.
        // GPUI fades each thing drawn by itself, which puts faded words over a faded fill, fainter than the web's. So a
        // filled one fades its fill, and says its words in what the picture would come to on the page.
        let faded_fill = disabled && on_fill;

        let button = el(&STYLES, "button")
            .tag("button")
            .class(&STYLES, variant.class())
            .when(small, |button| button.class(&STYLES, "small"))
            .map(|button| {
                self.classes.iter().fold(button, |button, (module, class)| {
                    button.class(module, class)
                })
            })
            // What a selector of a part made of it reads (`.split .more[aria-expanded='true']`).
            .when_some(self.expanded, |button, on| {
                button.attr("aria-expanded", if on { "true" } else { "false" })
            })
            .when_some(self.pressed, |button, on| {
                button.attr("aria-pressed", if on { "true" } else { "false" })
            })
            .when(busy, |button| {
                button
                    .class(&STYLES, "busy")
                    .attr("aria-busy", "true")
                    .attr("aria-disabled", "true")
            })
            .when(self.aria_disabled && !busy, |button| {
                button.attr("aria-disabled", "true")
            })
            .id(id.clone())
            .pointer(pointer)
            .disabled(disabled)
            .when(faded_fill, |button| {
                let (fill, ink) = match variant {
                    ButtonVariant::Ink => ("--ink-fill", "--on-ink"),
                    _ => ("--signal-fill", "--on-signal"),
                };
                button
                    .style("opacity", "1")
                    .style(
                        "background",
                        format!("color-mix(in srgb, var({fill}) 45%, transparent)"),
                    )
                    .style(
                        "color",
                        format!("color-mix(in srgb, var({ink}) 45%, var(--n-1))"),
                    )
            })
            .on(root)
            .finish(move |button| {
                let button = match self.key_shortcuts {
                    Some(keys) => {
                        gpui_kit::StatefulInteractiveElement::aria_keyshortcuts(button, keys)
                    }
                    None => button,
                };
                let button = button.aria(Aria {
                    disabled: disabled || busy || aria_disabled,
                    has_popup,
                    ..Aria::default()
                });
                if let Some(title) = self.title {
                    crate::observe::say(crate::observe::Said {
                        attrs: vec![("title".into(), title)],
                        ..Default::default()
                    });
                }
                button.observe().into_any_element()
            })
            .refine(&self.style);
        button
            .when(busy, |button| {
                button.element(
                    Spinner::new((id.clone(), "spinner"))
                        .size(SpinnerSize::Small)
                        .tone(if on_fill {
                            SpinnerTone::OnFill
                        } else {
                            SpinnerTone::Live
                        }),
                )
            })
            .when_some(icon.filter(|_| !busy), |button, icon| {
                button.child(El::new().tag("svg").styling(Icon::new(icon).size(12.)))
            })
            .map(|button| match self.content {
                Some(content) => button.element(content),
                // `.button > span`: a label longer than the room it has is cut, never run out of the button.
                None => {
                    let span = El::new().tag("span").text(self.label);
                    button.child(self.inline.into_iter().fold(span, El::inline))
                }
            })
            .when_some(trailing_icon, |button, icon| {
                // An `<svg>` of the button's, as a play's `querySelector('svg')` finds the web's.
                button.child(El::new().tag("svg").styling(Icon::new(icon).size(if small {
                    11.
                } else {
                    12.
                })))
            })
            .when_some(kbd.clone(), |button, kbd| {
                let key = Kbd::new(kbd).on_fill(on_fill);
                // Its wash is faded with the rest, which the unfaded button above doesn't do for it.
                button.element(if faded_fill {
                    let theme = cx.theme().tokens;
                    let ink = colour(match variant {
                        ButtonVariant::Ink => theme.on_ink,
                        _ => theme.on_signal,
                    });
                    key.bg(wash(ink, theme.kbd_fill_wash() * 0.45))
                        .border_color(wash(ink, theme.kbd_fill_ring() * 0.45))
                } else {
                    key
                })
            })
    }
}

/// A press heard as the web hears it: the button's own `onClick`, the one a slot composed after it, then the form's
/// submit, its default action.
fn pressed_then(
    own: Option<ClickHandler>,
    slotted: Option<ClickHandler>,
    submit: Option<Then>,
) -> Option<ClickHandler> {
    if submit.is_none() && slotted.is_none() {
        return own;
    }
    Some(Rc::new(
        move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
            for on in own.iter().chain(&slotted) {
                on(event, window, cx);
            }
            if let Some(submit) = &submit {
                submit(window, cx);
            }
        },
    ))
}

#[cfg(test)]
mod tests {
    use gpui_kit::IntoElement;

    use super::{Button, ButtonVariant};
    use crate::{
        forced::{self, Forced},
        primitives::harness::{Count, app, click, frame, inside, keys, open},
    };

    #[test]
    fn a_press_calls_it() {
        let presses = Count::default();
        let mut app = app();
        let pressed = presses.clone();
        let cx = open(&mut app, move |_, _| {
            let pressed = pressed.clone();
            Button::new("open", "Open task")
                .on_click(move |_, _, _| pressed.bump())
                .into_any_element()
        });
        click(inside(10., 10.), cx);
        assert_eq!(presses.get(), 1);
        // Enter and Space press it too, with focus on it.
        keys("enter", cx);
        keys("space", cx);
        assert_eq!(presses.get(), 3);
    }

    /// The Busy story's play: a busy button ignores a press, and says it's busy by saying it's disabled.
    #[test]
    fn busy_it_ignores_presses() {
        let presses = Count::default();
        let mut app = app();
        let pressed = presses.clone();
        let cx = open(&mut app, move |_, _| {
            let pressed = pressed.clone();
            Button::new("starting", "Starting")
                .busy(true)
                .on_click(move |_, _, _| pressed.bump())
                .into_any_element()
        });
        click(inside(10., 10.), cx);
        assert_eq!(presses.get(), 0);
        // It stays focusable: Tab reaches it, and Enter still does nothing.
        keys("tab enter", cx);
        assert_eq!(presses.get(), 0);
        #[cfg(feature = "test-support")]
        {
            let nodes = crate::primitives::harness::nodes(cx);
            let node = &nodes
                .iter()
                .find(|node| node.node.label() == Some("Starting"))
                .unwrap()
                .node;
            assert!(node.is_disabled());
            assert_eq!(node.role(), gpui_kit::Role::Button);
        }
    }

    /// `type="submit"` in a form: its own press, then the form's submit; a plain button there submits nothing.
    #[test]
    fn as_a_submit_it_submits_the_form_it_is_in() {
        use std::rc::Rc;

        use gpui_kit::{ParentElement, Styled};

        use crate::primitives::{dialog::Form, provide::Provide};

        let (presses, submits) = (Count::default(), Count::default());
        let mut app = app();
        let (pressed, submitted) = (presses.clone(), submits.clone());
        let cx = open(&mut app, move |_, _| {
            let (pressed, submitted) = (pressed.clone(), submitted.clone());
            let form = Form::new(Rc::new(move |_, _| submitted.bump()));
            Provide::new(
                Rc::new(form),
                gpui_kit::div()
                    .flex()
                    .child(
                        Button::new("save", "Save")
                            .submit(true)
                            .on_click(move |_, _, _| pressed.bump()),
                    )
                    .child(Button::new("cancel", "Cancel")),
            )
            .into_any_element()
        });
        click(inside(10., 10.), cx);
        assert_eq!((presses.get(), submits.get()), (1, 1));
        keys("enter", cx);
        assert_eq!((presses.get(), submits.get()), (2, 2));
        // Cancel, beside it, is a plain button.
        click(inside(80., 10.), cx);
        assert_eq!(submits.get(), 2);
    }

    #[test]
    fn as_a_submit_outside_a_form_it_is_a_button() {
        let presses = Count::default();
        let mut app = app();
        let pressed = presses.clone();
        let cx = open(&mut app, move |_, _| {
            let pressed = pressed.clone();
            Button::new("save", "Save")
                .submit(true)
                .on_click(move |_, _, _| pressed.bump())
                .into_any_element()
        });
        click(inside(10., 10.), cx);
        assert_eq!(presses.get(), 1);
    }

    /// A disabled filled button's words are painted whole, in what the web's faded picture comes to: not faded over a
    /// faded fill, which would leave them fainter than the web's.
    #[test]
    fn disabled_and_filled_its_words_are_painted_whole() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Button::new("allow", "Allow")
                .variant(ButtonVariant::Signal)
                .disabled(true)
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let line = cx.update(|window, _| crate::observe::painted_text(window).remove(0));
        assert_eq!((line.color.a, line.opacity), (1., 1.));
        assert!(line.color.l > 0.9, "{:?}", line.color);
    }

    #[test]
    fn disabled_it_swallows_a_press() {
        let (presses, parent) = (Count::default(), Count::default());
        let mut app = app();
        let (pressed, heard) = (presses.clone(), parent.clone());
        let cx = open(&mut app, move |_, _| {
            use gpui_kit::{InteractiveElement, ParentElement};
            let (pressed, heard) = (pressed.clone(), heard.clone());
            gpui_kit::div()
                .id("row")
                .on_mouse_down(gpui_kit::MouseButton::Left, move |_, _, _| heard.bump())
                .child(
                    Button::new("remove", "Remove project")
                        .variant(ButtonVariant::Danger)
                        .disabled(true)
                        .on_click(move |_, _, _| pressed.bump()),
                )
                .into_any_element()
        });
        click(inside(10., 10.), cx);
        keys("tab enter", cx);
        assert_eq!((presses.get(), parent.get()), (0, 0));
    }

    #[test]
    fn its_name_is_its_words_and_its_shortcut() {
        assert_eq!(Button::new("allow", "Allow").kbd("↵").name(), "Allow ↵");
        assert_eq!(Button::new("open", "Open task").name(), "Open task");
        assert_eq!(
            Button::new("x", "×").aria_label("Close").kbd("esc").name(),
            "Close"
        );
    }

    /// Pressed, it's drawn at `--scale-press` about its middle, eased there over `--press`, and comes back when let
    /// go; busy, it doesn't give.
    #[cfg(feature = "test-support")]
    #[test]
    fn it_gives_under_the_pointer_and_comes_back() {
        use althar_tokens as tokens;
        use gpui_kit::{Modifiers, MouseButton};

        use crate::primitives::harness::{after, frame, nodes};
        for busy in [false, true] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                Button::new("open", "Open task")
                    .busy(busy)
                    .into_any_element()
            });
            let width =
                |cx: &mut gpui_kit::VisualTestContext| f32::from(nodes(cx)[0].bounds.size.width);
            let rest = width(cx);
            cx.simulate_mouse_down(inside(10., 10.), MouseButton::Left, Modifiers::none());
            frame(cx);
            after(tokens::PRESS * 2, cx);
            let held = width(cx);
            match busy {
                false => assert!(
                    (held / rest - tokens::SCALE_PRESS).abs() < 1e-3,
                    "{held} of {rest}"
                ),
                true => assert_eq!(held, rest),
            }
            cx.simulate_mouse_up(inside(10., 10.), MouseButton::Left, Modifiers::none());
            frame(cx);
            after(tokens::PRESS * 2, cx);
            assert_eq!(width(cx), rest);
        }
    }

    #[test]
    fn a_forced_state_lands_on_the_button_made_in_it() {
        let taken = forced::within(std::rc::Rc::new(Forced::PRESSED), || {
            Button::new("open", "Open task").forced
        });
        assert_eq!(taken, Forced::PRESSED);
        assert_eq!(Button::new("open", "Open task").forced, Forced::NONE);
    }
}
