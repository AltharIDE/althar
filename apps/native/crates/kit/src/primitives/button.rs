//! `primitives/Button`: a press with words on it.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, Hsla, IntoElement,
    ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt, HasPopup},
    control::{FOCUS_OFFSET, eased, eased_number, edge, faded, focus_ring},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    motion::{press_scale, scaled},
    observe::Observe,
    primitives::{
        Kbd, Spinner, SpinnerSize, SpinnerTone,
        dialog::submit_form,
        handlers::Then,
        pressable::{ClickHandler, Pressable},
    },
    slot::{Slottable, Slotted},
    theme::colour,
};

/// `.button:disabled { opacity: 0.45 }`.
pub(crate) const DISABLED_OPACITY: f32 = 0.45;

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
    props: ButtonProps,
    on_click: Option<ClickHandler>,
    aria_label: Option<SharedString>,
    description: Option<SharedString>,
    pressed: Option<bool>,
    expanded: Option<bool>,
    has_popup: Option<HasPopup>,
    tab_index: Option<isize>,
    focus: Option<FocusHandle>,
    /// What the gallery forces on it, taken as it is made.
    forced: Forced,
    /// In a card's strip of next steps (`NextStep`'s `.press`), and whether in violet.
    strip: Option<bool>,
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
            props: ButtonProps::default(),
            on_click: None,
            aria_label: None,
            description: None,
            pressed: None,
            expanded: None,
            has_popup: None,
            tab_index: None,
            focus: None,
            forced: forced::take(Kind::new("button")),
            strip: None,
            submit: false,
            slot: Slotted::default(),
            style: StyleRefinement::default(),
        }
    }

    /// As a step in a card's strip (`.steps .press`): no shape of its own, its words in ink, or violet (`signal`),
    /// washed in violet under the pointer; its focus ring inside its edge, as the strip clips. The strip's sizes are
    /// the consumer's to set.
    pub(crate) fn strip(mut self, signal: bool) -> Button {
        self.strip = Some(signal);
        self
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

    pub fn busy(mut self, busy: bool) -> Button {
        self.props.busy = busy;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Button {
        self.props.disabled = disabled;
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

    /// `aria-describedby`'s words.
    pub fn description(mut self, description: impl Into<SharedString>) -> Button {
        self.description = Some(description.into());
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

/// How a button looks where the pointer has it: what its variant's rules say.
struct Look {
    background: Hsla,
    ink: Hsla,
    /// The inset hairline, transparent where it has none.
    edge: Hsla,
    /// How much of `--lift` it casts: all of it raised, none pressed.
    lift: f32,
}

fn look(variant: ButtonVariant, hovered: bool, active: bool, busy: bool, cx: &App) -> Look {
    let theme = cx.theme().tokens;
    let none = colour(tokens::Rgba::TRANSPARENT);
    match variant {
        ButtonVariant::Default | ButtonVariant::Danger => {
            let danger = variant == ButtonVariant::Danger;
            let background = match (danger, active, hovered) {
                (true, true, _) => theme.danger_hover,
                (true, false, true) => theme.danger_dim,
                (false, true, _) => theme.hover_paper,
                _ => theme.paper,
            };
            Look {
                background: colour(background),
                ink: colour(if danger { theme.danger } else { theme.t_1 }),
                edge: colour(if active || hovered {
                    theme.line_3
                } else {
                    theme.line_2
                }),
                lift: if active { 0. } else { 1. },
            }
        }
        ButtonVariant::Signal => Look {
            background: colour(match (active, hovered || busy) {
                (true, _) => theme.signal_fill_pressed,
                (false, true) => theme.signal_fill_hover,
                (false, false) => theme.signal_fill,
            }),
            ink: colour(theme.on_signal),
            edge: none,
            lift: 0.,
        },
        ButtonVariant::Ink => Look {
            background: colour(match (active, hovered) {
                (true, _) => theme.ink_pressed,
                (false, true) => theme.ink_hover,
                (false, false) => theme.ink_fill,
            }),
            ink: colour(theme.on_ink),
            edge: none,
            lift: 0.,
        },
        ButtonVariant::Quiet => Look {
            background: match (active, hovered) {
                (true, _) => colour(theme.pressed_paper),
                (false, true) => colour(theme.sunk),
                (false, false) => none,
            },
            ink: colour(if hovered { theme.t_1 } else { theme.t_3 }),
            edge: none,
            lift: 0.,
        },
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
        // `:hover:not(:disabled, .busy)` and `:active:not(:disabled, .busy)`.
        let inert = disabled || busy;
        let hovered = pointer.hovered && !inert;
        let active = pointer.held && !inert;
        let mut look = look(variant, hovered, active, busy, cx);
        if let Some(signal) = self.strip {
            // `.steps .step .press.signal:hover:not(:disabled)`: busy, it still washes.
            let theme = cx.theme().tokens;
            let (over, held) = (pointer.hovered && !disabled, pointer.held && !disabled);
            match signal {
                true => {
                    look.ink = colour(theme.signal);
                    if held {
                        look.background = colour(theme.signal_hover);
                    } else if over {
                        look.background = colour(theme.signal_dim);
                    }
                }
                // `.steps .press { color: var(--t-2) }`, under `.quiet:hover`'s.
                false if !hovered => look.ink = colour(theme.t_2),
                false => {}
            }
        }
        let background = eased((id.clone(), "background"), look.background, window, cx);
        let ink = eased((id.clone(), "color"), look.ink, window, cx);
        let edge_colour = eased((id.clone(), "edge"), look.edge, window, cx);
        let lift = eased_number((id.clone(), "lift"), look.lift, window, cx);
        let opacity = eased_number(
            (id.clone(), "opacity"),
            if disabled { DISABLED_OPACITY } else { 1. },
            window,
            cx,
        );
        // `:active:not(:disabled, .busy, [aria-disabled='true'])`.
        let scale = press_scale(id.clone(), active, window, cx);

        let radius = if small { 6. } else { 7. };
        let mut shadows = vec![edge(1., edge_colour)];
        if lift > 0. {
            shadows.extend(faded(cx.theme().tokens.lift, lift));
        }
        let on_fill = variant.filled();

        let mut button = root
            .relative()
            .flex()
            .items_center()
            .gap(px(if small { 6. } else { 7. }))
            .h(px(if small { 26. } else { 30. }))
            .px(px(if small { 9. } else { 12. }))
            .max_w_full()
            .rounded(px(radius))
            .text_size(px(if small { 12. } else { 12.5 }))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .bg(background)
            .text_color(ink)
            .shadow(shadows)
            .opacity(opacity);
        button.style().refine(&self.style);

        let content = self.content.unwrap_or_else(|| {
            // `.button > span`: a label longer than the room it has is cut, never run out of the button.
            div()
                .min_w(px(0.))
                .overflow_hidden()
                .text_ellipsis()
                .child(self.label)
                .into_any_element()
        });
        let button = button
            .when(busy, |button| {
                button.child(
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
                button.child(Icon::new(icon).size(12.))
            })
            .child(content)
            .when_some(trailing_icon, |button, icon| {
                button.child(Icon::new(icon).size(if small { 11. } else { 12. }))
            })
            .when_some(kbd.clone(), |button, kbd| {
                button.child(Kbd::new(kbd).on_fill(on_fill))
            })
            .when(pointer.focus_visible, |button| {
                // `.signal:focus-visible, .ink:focus-visible { outline-offset: 2px }`; in a strip, which clips, inside.
                let (radius, offset) = match (self.strip, on_fill) {
                    (Some(_), _) => (0., -2.),
                    (None, true) => (radius, 2.),
                    (None, false) => (radius, FOCUS_OFFSET),
                };
                button.child(focus_ring(radius, offset, cx))
            })
            .aria(Aria {
                disabled: disabled || busy,
                has_popup,
                ..Aria::default()
            })
            .observe();
        scaled(button, scale)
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
        primitives::harness::{Count, app, click, inside, keys, open},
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
