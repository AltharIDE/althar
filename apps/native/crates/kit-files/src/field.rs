//! A line of text to type, bare, as the viewer's own `<input>`s are (the find field, the page number, the
//! password): its look is its module's class around it, as the web's is its `className`.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, Entity, Focusable as _, InteractiveElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div, px,
};

use althar_kit::{ActiveTheme as _, aria::Aria, css::El, primitives::LineInput, theme::colour};

/// What hears the words typed.
pub type OnWords = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What a field's change handler is now, read by the one subscription the field made.
#[derive(Default)]
struct Listening {
    on_change: Option<OnWords>,
    on_enter: Option<OnWords>,
    subscription: Option<Subscription>,
}

/// How it is made.
#[derive(Default)]
pub struct Line {
    pub masked: bool,
    pub invalid: bool,
    pub on_change: Option<OnWords>,
    pub on_enter: Option<OnWords>,
    /// The placeholder is the browser's own grey, where the module gives it none.
    pub plain_placeholder: bool,
    /// What describes it: the message it answers to.
    pub description: Option<String>,
    /// `text-align: center`, which the input sets its own line by.
    pub centred: bool,
    /// Its spelling isn't checked (`spellCheck={false}`).
    pub unchecked: bool,
}

/// The field's state: what is typed in it.
pub fn state_of(
    id: &ElementId,
    value: &str,
    placeholder: &str,
    masked: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let (value, placeholder) = (value.to_owned(), SharedString::from(placeholder.to_owned()));
    window.use_keyed_state((id.clone(), "line"), cx, move |window, cx| {
        let mut input = InputState::new(window, cx)
            .placeholder(placeholder.clone())
            .default_value(value.clone());
        if masked {
            input = input.masked(true);
        }
        input
    })
}

/// A text input named `label`, showing `value` (set again where it changes from outside while it isn't focused).
#[allow(clippy::too_many_arguments)]
pub fn line(
    host_el: El,
    id: impl Into<ElementId>,
    value: &str,
    placeholder: &str,
    label: &str,
    options: Line,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let id: ElementId = id.into();
    let theme = cx.theme().tokens;
    let state = state_of(&id, value, placeholder, options.masked, window, cx);
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    if !focused && state.read(cx).value().as_ref() != value {
        let value = value.to_owned();
        state.update(cx, |input, cx| input.set_value(value, window, cx));
    }
    state.update(cx, |input, _| {
        input.set_editor_style(InputEditorStyle {
            foreground: colour(theme.t_1),
            muted_foreground: if options.plain_placeholder {
                colour(althar_tokens::Rgba::new(
                    117. / 255.,
                    117. / 255.,
                    117. / 255.,
                    1.,
                ))
            } else {
                colour(theme.t_3)
            },
            caret: colour(theme.t_1),
            selection: colour(theme.selection),
            diagnostics: althar_kit::spelling::marks(),
            ..InputEditorStyle::default()
        })
    });
    let listening =
        window.use_keyed_state((id.clone(), "listening"), cx, |_, _| Listening::default());
    listening.update(cx, |listening, _| {
        listening.on_change = options.on_change.clone();
        listening.on_enter = options.on_enter.clone();
    });
    if listening.read(cx).subscription.is_none() {
        let handler = listening.downgrade();
        let subscription = window.subscribe(&state, cx, move |state, event, window, cx| {
            let Some(listening) = handler.upgrade() else {
                return;
            };
            match event {
                InputEvent::Change => {
                    let on = listening.read(cx).on_change.clone();
                    if let Some(on) = on {
                        on(&state.read(cx).value(), window, cx);
                    }
                }
                InputEvent::PressEnter { .. } => {
                    let on = listening.read(cx).on_enter.clone();
                    if let Some(on) = on {
                        on(&state.read(cx).value(), window, cx);
                    }
                }
                _ => {}
            }
        });
        listening.update(cx, |listening, _| {
            listening.subscription = Some(subscription)
        });
    }
    let typed = state.read(cx).value();
    let host = div()
        .id(id)
        .role(Role::TextInput)
        .aria_label(label.to_owned());
    let host = if typed.is_empty() {
        host
    } else {
        // A password is a bullet a letter, as Chromium's tree says it.
        host.aria_value(match options.masked {
            true => SharedString::from("•".repeat(typed.chars().count())),
            false => typed,
        })
    };
    let words = div()
        .flex()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .items_center()
        .child(
            LineInput::new(&state)
                .centred(options.centred)
                .spell_check(!options.unchecked),
        );
    let host = match options.description {
        Some(description) => host.aria_description(description),
        None => host,
    };
    let focus = state.read(cx).focus_handle(cx);
    crate::a11y::said_field(
        host_el,
        host,
        Aria {
            invalid: options.invalid,
            ..Aria::default()
        },
        focus,
    )
    .element(words)
}
