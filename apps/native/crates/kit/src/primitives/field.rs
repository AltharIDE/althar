//! `primitives/Field`: one line of text to type (`Field`), several (`FieldArea`), and why what's in one will not do
//! (`FieldError`).

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AlignSelf, AnyElement, App, Bounds, BoxShadow, DefiniteLength, Element, ElementId, Entity,
    Focusable as _, FontWeight, GlobalElementId, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, ParentElement, Pixels, Refineable, RenderOnce, Role, SharedString, Size,
    StatefulInteractiveElement, Style, StyleRefinement, Styled, Subscription, TextStyleRefinement,
    WeakEntity, Window,
    base::input::{InputEditorStyle, InputEvent, InputState, Textarea, TextareaState},
    baseline_in_line, div,
    prelude::FluentBuilder as _,
    px, relative, rounded_heights,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{eased, eased_number},
    fonts::{Family, input_width},
    forced::{self, Forced, Kind},
    observe::Observe as _,
    primitives::{
        Problem, ProblemSize,
        dialog::submit_form,
        form_row::RowName,
        handlers::Then,
        provide::provided,
        pull_grip::{Pulled, pull_grip},
    },
    text::{Tracking, Typed as _},
    theme::colour,
};

/// `font-size: 12.5px`, and the large field's 16px.
const SIZE: f32 = 12.5;
const LARGE: f32 = 16.;
/// The root's `line-height: 1.45`, which a field inherits (`font: inherit`), and an area's own 1.5.
const LINE: f32 = 1.45;
const AREA_LINE: f32 = 1.5;
/// `.area { padding: 7px 10px }`.
const AREA_PAD_Y: f32 = 7.;
/// How wide an area is where nothing says: a browser's twenty columns of the kit's words at their size, and its padding.
const AREA_WIDE: f32 = 190.;
/// What the line an area stands on has under its baseline, in the kit's words at their size.
const AREA_UNDER: f32 = 4.5;

/// A field's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldSize {
    #[default]
    Default,
    /// A name you are giving something, set like a title.
    Large,
}

/// What a story's JSON gives a field, or an area.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FieldProps {
    pub size: FieldSize,
    /// What is in it will not do. Give it the words that say why ([`Field::description`]).
    pub invalid: bool,
    pub disabled: bool,
    pub placeholder: Option<String>,
    /// What it holds when it is first drawn.
    pub default_value: Option<String>,
    /// Its name, where no row names it.
    #[serde(rename = "aria-label")]
    pub aria_label: Option<String>,
    /// An area's height, in lines (5 unless told).
    pub rows: Option<usize>,
}

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// One line of text to type: a note, a URL, a name. Paper with a hairline, and violet while you type in it. It needs a
/// name: the [`crate::primitives::FormRow`] around it, or its own (`aria_label`).
///
/// The text is gpui-base's input (`InputState`, kept by the field's id), which edits, selects and scrolls as a
/// browser's does; the field is the frame round it. The frame carries the textbox's role, name, description and
/// value, since gpui-base's input has no description to give, so a screen reader reads the field as the web's input,
/// and the input under it only takes the focus. A disabled field is drawn as its words alone, in the third ink, as
/// CSS draws it: gpui-base's disabled input dims its own ink by half, which isn't the web's colour.
#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    props: FieldProps,
    area: bool,
    /// Whether an area is pulled by its corner: not where its consumer says `resize: none`.
    pulled: bool,
    /// Whether it finds in a list it opened, as a `combobox` does.
    combobox: bool,
    /// What is typed is hidden, as a password's is.
    masked: bool,
    /// It can be read and copied, not changed (`readOnly`).
    read_only: bool,
    /// The most it holds, in UTF-16 units, as `maxLength` counts them.
    longest: Option<usize>,
    /// It finds in what is under it (`type="search"`).
    search: bool,
    description: Option<SharedString>,
    on_change: Option<ChangeHandler>,
    /// Enter in an area sends rather than breaking the line.
    enter_sends: bool,
    /// Its spelling isn't checked (`spellCheck={false}`).
    unchecked: bool,
    said_invalid: bool,
    on_secondary_enter: Option<Then>,
    focus_when: Option<Rc<Cell<bool>>>,
    /// The line its consumer keeps ([`Field::on_line`]).
    line: Option<Entity<InputState>>,
    forced: Forced,
    attrs: Vec<(SharedString, SharedString)>,
    given_on: Option<SharedString>,
    selects: bool,
    /// What the consumer sets on the root, as a `className` or a `style` does.
    style: StyleRefinement,
}

impl Field {
    /// A field of one line.
    pub fn new(id: impl Into<ElementId>) -> Field {
        Field::made(id.into(), false)
    }

    /// `FieldArea`: several lines of text to type: a description, a body. A field that runs down the page.
    ///
    /// As tall as its rows until the person pulls it by its corner (`resize: vertical`).
    pub fn area(id: impl Into<ElementId>) -> Field {
        Field::made(id.into(), true)
    }

    /// An area as tall as its consumer makes it, with no corner to pull (`resize: none`).
    pub fn fixed(mut self) -> Field {
        self.pulled = false;
        self
    }

    fn made(id: ElementId, area: bool) -> Field {
        Field {
            id,
            props: FieldProps::default(),
            area,
            pulled: area,
            combobox: false,
            masked: false,
            read_only: false,
            longest: None,
            search: false,
            description: None,
            on_change: None,
            on_secondary_enter: None,
            enter_sends: false,
            unchecked: false,
            said_invalid: false,
            focus_when: None,
            line: None,
            attrs: Vec::new(),
            given_on: None,
            selects: false,
            forced: forced::take(Kind::new(if area { "textarea" } else { "input" })),
            style: StyleRefinement::default(),
        }
    }

    /// A field that finds in the list it opened (`role="combobox"`, `aria-expanded`, `aria-haspopup="listbox"`): a
    /// select's or a branch picker's search.
    pub fn combobox(mut self) -> Field {
        self.combobox = true;
        self
    }

    pub fn props(mut self, props: FieldProps) -> Field {
        self.props = props;
        self
    }

    pub fn size(mut self, size: FieldSize) -> Field {
        self.props.size = size;
        self
    }

    /// What is typed is hidden, as an `<input type="password">` hides it: a dot for each letter, to a screen
    /// reader too.
    pub fn masked(mut self, masked: bool) -> Field {
        self.masked = masked;
        self
    }

    /// `maxLength`: a letter typed past it is refused, and what is pasted past it is cut.
    pub fn max_length(mut self, longest: usize) -> Field {
        self.longest = Some(longest);
        self
    }

    /// What it holds can be read and copied, not changed, as an `<input readOnly>`.
    pub fn read_only(mut self, read_only: bool) -> Field {
        self.read_only = read_only;
        self
    }

    /// A field to find with, as an `<input type="search">`: a searchbox to a screen reader.
    pub fn search(mut self) -> Field {
        self.search = true;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Field {
        self.props.invalid = invalid;
        self
    }

    /// Invalid to a screen reader and not to the eye, as an `aria-invalid` put on the web's field by its caller.
    pub fn said_invalid(mut self, invalid: bool) -> Field {
        self.said_invalid = invalid;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Field {
        self.props.disabled = disabled;
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Field {
        self.props.placeholder = Some(placeholder.into());
        self
    }

    /// What it holds when it is first drawn.
    pub fn default_value(mut self, value: impl Into<String>) -> Field {
        self.props.default_value = Some(value.into());
        self
    }

    /// Its name, where no row names it.
    pub fn aria_label(mut self, label: impl Into<String>) -> Field {
        self.props.aria_label = Some(label.into());
        self
    }

    /// The words that describe it, as `aria-describedby` points at them: why what's in it will not do.
    pub fn description(mut self, description: impl Into<SharedString>) -> Field {
        self.description = Some(description.into());
        self
    }

    /// What it holds chosen whole when [`focus_when`](Field::focus_when) gives it the focus, so typing replaces it.
    pub fn selects_on_focus(mut self) -> Field {
        self.selects = true;
        self
    }

    /// Its value given again, as [`default_value`](Field::default_value) says it now, each time `key` changes: what a
    /// controlled `<input>`'s owner does by setting `value`, in the one line, or area, the field keeps. Keyed by the
    /// value itself, it is controlled: what is typed comes back as the value and moves nothing.
    pub fn given_again_on(mut self, key: impl Into<SharedString>) -> Field {
        self.given_on = Some(key.into());
        self
    }

    /// An attribute of the web's `<input>` a play reads (`data-own-escape`), which the tree doesn't say.
    pub fn attr(mut self, name: &'static str, value: impl Into<SharedString>) -> Field {
        self.attrs.push((name.into(), value.into()));
        self
    }

    /// An area's height, in lines.
    pub fn rows(mut self, rows: usize) -> Field {
        self.props.rows = Some(rows);
        self
    }

    /// The line the field `id` keeps (gpui-base's `InputState`), for a consumer that focuses it, selects what it
    /// holds, sets it or hears it go, as a `ref` lets the web's: the same one the field draws, made here first if the
    /// field hasn't been drawn yet. GPUI keeps a state by where it is, and every element of the engine's is a place of its
    /// own: a field drawn in one, or as one, is given it too ([`Field::on_line`]).
    pub fn state(
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<InputState> {
        // What a component keeps, GPUI keeps under its type's name.
        let id = id.into();
        window.with_id(ElementId::from(std::any::type_name::<Field>()), |window| {
            window.use_keyed_state((id, "line"), cx, InputState::new)
        })
    }

    /// Draws `line`, which its consumer keeps ([`Field::state`]), wherever the field is drawn in what it draws.
    pub fn on_line(mut self, line: &Entity<InputState>) -> Field {
        self.line = Some(line.clone());
        self
    }

    /// Whether its spelling is checked (`spellCheck`), as a browser checks it unless it is told not to.
    pub fn spell_check(mut self, checked: bool) -> Field {
        self.unchecked = !checked;
        self
    }

    /// Called with what it holds each time it changes.
    pub fn on_change(
        mut self,
        on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Field {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// Called as Cmd+Enter (Ctrl+Enter off macOS) goes down in an area, which sends what it holds where Enter is a new
    /// line, as a consumer's `onKeyDown` does on the web.
    pub fn on_secondary_enter(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Field {
        self.on_secondary_enter = Some(Rc::new(on));
        self
    }

    /// Enter in an area sends, as a consumer's `onKeyDown` takes it on the web, and Shift+Enter starts a line. Said as
    /// the field is first drawn.
    pub fn on_enter(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Field {
        self.on_secondary_enter = Some(Rc::new(on));
        self.enter_sends = true;
        self
    }

    /// Focus goes into it as it is next drawn after `asked` is set, as the web's `ref.current.focus()`; drawing it puts
    /// `asked` back.
    pub fn focus_when(mut self, asked: Rc<Cell<bool>>) -> Field {
        self.focus_when = Some(asked);
        self
    }
}

/// Provided around a form: set, focus goes to the first field in it that says it lacks something as it is next drawn, as
/// the web's forms focus their first `[aria-invalid="true"]`; that field puts it back.
#[derive(Clone, Default)]
pub struct FirstInvalid(pub Rc<Cell<bool>>);

impl Styled for Field {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How long a text is as `maxLength` counts it: in the units a script counts a string by.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// What a field should hold where `value` is over `longest`: what it held before, where that was already full, else
/// `value` cut short. `None` where `value` will do: one given longer than it may be is only ever shortened.
fn within_length(longest: usize, before: &str, value: &str) -> Option<SharedString> {
    if units(value) <= longest || units(value) < units(before) {
        return None;
    }
    if units(before) >= longest {
        return Some(SharedString::from(before.to_owned()));
    }
    let mut taken = 0;
    Some(
        value
            .chars()
            .take_while(|letter| {
                taken += letter.len_utf16();
                taken <= longest
            })
            .collect::<String>()
            .into(),
    )
}

#[cfg(test)]
mod length_tests {
    use super::within_length;

    #[test]
    fn holds_to_the_longest() {
        assert_eq!(within_length(4, "abc", "abcd"), None);
        assert_eq!(within_length(4, "abcd", "abXcd"), Some("abcd".into()));
        assert_eq!(within_length(4, "", "abcdefg"), Some("abcd".into()));
        assert_eq!(within_length(4, "abcdef", "abcde"), None);
        assert_eq!(within_length(4, "abcdef", "abcdefg"), Some("abcdef".into()));
    }
}

/// The input a field keeps, one line or several.
#[derive(Clone)]
enum Kept {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

impl Kept {
    fn value(&self, cx: &App) -> SharedString {
        match self {
            Kept::Line(state) => state.read(cx).value(),
            Kept::Lines(state) => state.read(cx).value(),
        }
    }

    fn focused(&self, window: &Window, cx: &App) -> bool {
        self.focus(cx).is_focused(window)
    }

    /// `field`, the node that stands for the input to a screen reader, with its text, caret and selection.
    fn read_by(
        &self,
        field: gpui_kit::Stateful<gpui_kit::Div>,
        window: &Window,
        cx: &App,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        match self {
            Kept::Line(state) => match state.read(cx).accessible_text(window) {
                Some(text) => field.a11y_synthetic_children(text),
                None => field,
            },
            Kept::Lines(state) => match state.read(cx).accessible_text(window) {
                Some(text) => field.a11y_synthetic_children(text),
                None => field,
            },
        }
    }

    /// The input's focus: what the field takes.
    fn focus(&self, cx: &App) -> gpui_kit::FocusHandle {
        match self {
            Kept::Line(state) => state.read(cx).focus_handle(cx),
            Kept::Lines(state) => state.read(cx).focus_handle(cx),
        }
    }

    /// All it holds chosen, as `field.select()` does. Asked of the line itself: an action would go to what the last frame
    /// drew with the focus, which a field that is still opening isn't yet.
    fn select_all(&self, window: &mut Window, cx: &mut App) {
        match self {
            Kept::Line(state) => state.update(cx, |input, cx| input.select_all(window, cx)),
            Kept::Lines(state) => state.update(cx, |input, cx| input.select_all(window, cx)),
        }
    }

    fn update(&self, style: &InputEditorStyle, disabled: bool, cx: &mut App) {
        match self {
            Kept::Line(state) => state.update(cx, |input, cx| {
                input.set_editor_style(style.clone());
                input.set_disabled(disabled, cx);
            }),
            Kept::Lines(state) => state.update(cx, |input, cx| {
                input.set_editor_style(style.clone());
                input.set_disabled(disabled, cx);
            }),
        }
    }
}

/// What the field's change handler is now, read by the subscription the field made once.
#[derive(Default)]
struct Listening {
    on_change: Option<ChangeHandler>,
    /// What submits the form the field is in.
    submit: Option<Then>,
    /// What Cmd/Ctrl+Enter in an area does.
    secondary: Option<Then>,
    subscription: Option<Subscription>,
    /// `maxLength`, and what it held when it last did: a change past it is undone or cut.
    longest: Option<usize>,
    last: SharedString,
    /// What was last told of words still being composed: an `<input>` says each of their changes too.
    composed: Option<SharedString>,
}

/// What a field holds once `value` is put in it, as far as it may be long: the change is heard here, and `state` is given
/// back what is over.
fn held_to(
    listening: &WeakEntity<Listening>,
    value: SharedString,
    put_back: impl FnOnce(SharedString, &mut App),
    cx: &mut App,
) -> SharedString {
    let Some(listening) = listening.upgrade() else {
        return value;
    };
    let over = {
        let listening = listening.read(cx);
        listening
            .longest
            .and_then(|longest| within_length(longest, &listening.last, &value))
    };
    let held = over.clone().unwrap_or(value);
    listening.update(cx, |listening, _| listening.last = held.clone());
    if let Some(over) = over {
        put_back(over, cx);
    }
    held
}

/// Tells what a field holds as its words are composed, and once they are given up: its own change comes only with what
/// is picked.
fn hear_composing(
    listening: &WeakEntity<Listening>,
    composing: bool,
    value: SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(listening) = listening.upgrade() else {
        return;
    };
    let told = listening.update(cx, |listening, _| {
        if !composing && listening.composed.is_none() {
            return None;
        }
        let new = listening.composed.as_ref().unwrap_or(&listening.last) != &value;
        listening.composed = composing.then(|| value.clone());
        listening.on_change.clone().filter(|_| new)
    });
    if let Some(told) = told {
        told(&value, window, cx);
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        // Named by its own label, or by the row's: a row names a field as a `<label for>` does, by all its words, the
        // note's too.
        let row = provided::<RowName>();
        let name = self
            .props
            .aria_label
            .clone()
            .map(SharedString::from)
            .or_else(|| {
                row.as_ref().map(|row| match &row.note {
                    Some(note) => SharedString::from(format!("{} {note}", row.label)),
                    None => row.label.clone(),
                })
            });
        let description = self.description.clone();
        let large = self.props.size == FieldSize::Large && !self.area;
        let disabled = self.props.disabled || crate::control::fieldset_disabled(cx);
        let invalid = self.props.invalid;
        let said_invalid = self.said_invalid;
        let rows = self.props.rows.unwrap_or(5);
        let font = if large { LARGE } else { SIZE };
        let line = if self.area { AREA_LINE } else { LINE };

        let placeholder = SharedString::from(self.props.placeholder.clone().unwrap_or_default());
        let default = self.props.default_value.clone();
        let masked = self.masked && !self.area;
        let read_only = self.read_only && !self.area;
        // Its value given again, where what it is given on has changed since the last frame.
        let key = window.use_keyed_state((self.id.clone(), "given-on"), cx, {
            let key = self.given_on.clone();
            move |_, _| key
        });
        let again = *key.read(cx) != self.given_on;
        if again {
            key.update(cx, |key, _| *key = self.given_on.clone());
            window.request_animation_frame();
        }
        let kept = if self.area {
            let (first, sends) = (default.clone(), self.enter_sends);
            let goes_on = (self.focus_when.as_ref()).is_some_and(|focus| focus.get());
            let area = window.use_keyed_state((self.id.clone(), "area"), cx, |window, cx| {
                let mut area = TextareaState::new(window, cx)
                    .rows(rows)
                    .placeholder(placeholder.clone())
                    .submit_on_enter(sends);
                if let Some(value) = first {
                    let end = value.len();
                    area = area.default_value(value);
                    // Opened to go on with what is there: the caret after it.
                    if goes_on {
                        area.set_selected_range(end..end, cx);
                    }
                }
                area
            });
            if again && area.read(cx).value() != default.clone().unwrap_or_default() {
                let value = default.unwrap_or_default();
                area.update(cx, |area, cx| {
                    if area.value() != value {
                        area.set_value(value, window, cx);
                    }
                });
            }
            Kept::Lines(area)
        } else {
            let line = self.line.clone().unwrap_or_else(|| {
                window.use_keyed_state((self.id.clone(), "line"), cx, |window, cx| {
                    InputState::new(window, cx)
                })
            });
            // Given once what the field says it starts with, whoever made its line (`Field::state`), and whatever was put
            // in it before it was drawn stays.
            let given = window.use_keyed_state((self.id.clone(), "given"), cx, |_, _| false);
            if again && line.read(cx).value() != default.clone().unwrap_or_default() {
                let value = default.clone().unwrap_or_default();
                line.update(cx, |input, cx| {
                    // What it holds already moves no caret, and nothing it is scrolled to; anything else has it after it.
                    if input.value() != value {
                        let end = value.len();
                        input.set_value(value, window, cx);
                        input.set_selected_range(end..end, cx);
                    }
                });
            }
            if !*given.read(cx) {
                given.update(cx, |given, _| *given = true);
                line.update(cx, |input, cx| {
                    input.set_masked(masked, window, cx);
                    if let Some(value) = default.filter(|_| input.value().is_empty()) {
                        input.set_value(value, window, cx);
                    }
                    input.set_readonly(read_only, cx);
                });
            }
            // Held while something is on its way, and given back after it.
            let held = window.use_keyed_state((self.id.clone(), "held"), cx, |_, _| read_only);
            if held.update(cx, |held, _| std::mem::replace(held, read_only)) != read_only {
                line.update(cx, |input, cx| input.set_readonly(read_only, cx));
            }
            // What it says where it holds nothing is the field's own, whenever that changes.
            let says = window.use_keyed_state((self.id.clone(), "says"), cx, |_, _| None);
            if says.read(cx).as_ref() != Some(&placeholder) {
                says.update(cx, |says, _| *says = Some(placeholder.clone()));
                line.update(cx, |input, cx| {
                    input.set_placeholder(placeholder.clone(), window, cx)
                });
            }
            Kept::Line(line)
        };
        kept.update(
            &InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                diagnostics: crate::spelling::marks(),
                ..InputEditorStyle::default()
            },
            disabled,
            cx,
        );
        // The change handler as this frame gives it, called by the one subscription the field keeps.
        let listening = window.use_keyed_state((self.id.clone(), "listening"), cx, |_, _| {
            Listening::default()
        });
        let submit = submit_form();
        let (held, composing) = match &kept {
            Kept::Line(state) => (state.read(cx).value(), state.read(cx).is_composing()),
            Kept::Lines(state) => (state.read(cx).value(), state.read(cx).is_composing()),
        };
        let longest = self.longest;
        listening.update(cx, |listening, _| {
            listening.longest = longest;
            // Drawn before a change of its own is heard, it may hold a letter too many: only what it was given is let be
            // longer than it may.
            let given = again || listening.subscription.is_none();
            if !composing && (given || longest.is_none_or(|longest| units(&held) <= longest)) {
                listening.last = held;
            }
            listening.on_change = self.on_change.clone();
            listening.submit = submit;
            listening.secondary = self.on_secondary_enter.clone();
        });
        if listening.read(cx).subscription.is_none() {
            let handler = listening.downgrade();
            let on_change = move |value: SharedString, window: &mut Window, cx: &mut App| {
                let on_change = handler.upgrade().and_then(|listening| {
                    listening.update(cx, |listening, _| {
                        let told = listening.composed.take().as_ref() == Some(&value);
                        listening.on_change.clone().filter(|_| !told)
                    })
                });
                if let Some(on_change) = on_change {
                    on_change(&value, window, cx);
                }
            };
            let handler = listening.downgrade();
            let sends = self.enter_sends;
            let composes = listening.downgrade();
            let composed = match &kept {
                Kept::Line(state) => window.observe(state, cx, move |state, window, cx| {
                    let state = state.read(cx);
                    let (composing, value) = (state.is_composing(), state.value());
                    hear_composing(&composes, composing, value, window, cx)
                }),
                Kept::Lines(state) => window.observe(state, cx, move |state, window, cx| {
                    let state = state.read(cx);
                    let (composing, value) = (state.is_composing(), state.value());
                    hear_composing(&composes, composing, value, window, cx)
                }),
            };
            let subscription = match &kept {
                // Enter in a line submits the form it is in, as an `<input>`'s does.
                Kept::Line(state) => {
                    window.subscribe(state, cx, move |state, event, window, cx| match event {
                        InputEvent::Change => {
                            let value = state.read(cx).value();
                            let put_back = |over, cx: &mut App| {
                                state.update(cx, |input, cx| input.set_value(over, window, cx))
                            };
                            let value = held_to(&handler, value, put_back, cx);
                            on_change(value, window, cx)
                        }
                        InputEvent::PressEnter { .. } => {
                            let submit = handler
                                .upgrade()
                                .and_then(|listening| listening.read(cx).submit.clone());
                            if let Some(submit) = submit {
                                submit(window, cx);
                            }
                        }
                        _ => {}
                    })
                }
                Kept::Lines(state) => {
                    window.subscribe(state, cx, move |state, event, window, cx| match event {
                        InputEvent::Change => {
                            let value = state.read(cx).value();
                            let put_back = |over, cx: &mut App| {
                                state.update(cx, |input, cx| input.set_value(over, window, cx))
                            };
                            let value = held_to(&handler, value, put_back, cx);
                            on_change(value, window, cx)
                        }
                        InputEvent::PressEnter {
                            secondary, shift, ..
                        } if *secondary || (sends && !*shift) => {
                            let secondary = handler
                                .upgrade()
                                .and_then(|listening| listening.read(cx).secondary.clone());
                            if let Some(secondary) = secondary {
                                secondary(window, cx);
                            }
                        }
                        _ => {}
                    })
                }
            };
            listening.update(cx, |listening, _| {
                listening.subscription = Some(Subscription::join(subscription, composed))
            });
        }

        // Both are put back, whichever asked.
        let asked = self
            .focus_when
            .as_ref()
            .is_some_and(|asked| asked.replace(false));
        let first = (invalid || said_invalid)
            && provided::<FirstInvalid>().is_some_and(|first| first.0.replace(false));
        if (asked || first) && !disabled {
            kept.focus(cx).focus(window, cx);
            if self.selects {
                kept.select_all(window, cx);
            }
        }
        // Tab into one line chooses what it holds, as a browser's does; not into several.
        super::tabbing::hear(cx);
        let had = window.use_keyed_state((self.id.clone(), "had"), cx, |_, _| false);
        let has = kept.focused(window, cx);
        if had.update(cx, |had, _| std::mem::replace(had, has)) != has
            && has
            && !self.area
            && super::tabbing::tabbed()
        {
            kept.select_all(window, cx);
        }
        let hovered = window.use_keyed_state((self.id.clone(), "hovered"), cx, |_, _| false);
        let hover = (*hovered.read(cx) || self.forced.hover) && !disabled;
        let focused = (kept.focused(window, cx) || self.forced.focus) && !disabled;

        // `box-shadow: inset 0 0 0 1px var(--field-edge)`, and its hover, focus and invalid forms, eased together.
        let (edge, width) = match (invalid, focused, hover) {
            (true, true, _) => (theme.danger, 1.5),
            (true, false, _) => (theme.danger, 1.),
            (false, true, _) => (theme.signal, 1.5),
            (false, false, true) => (theme.field_edge_hover, 1.),
            (false, false, false) => (theme.field_edge, 1.),
        };
        let edge = eased((self.id.clone(), "edge"), colour(edge), window, cx);
        let width = eased_number((self.id.clone(), "edge-width"), width, window, cx);

        let value = kept.value(cx);
        let ink = if disabled { theme.t_3 } else { theme.t_1 };
        let words: AnyElement = if disabled {
            // A disabled field is its words alone, where the input would put them.
            let shown = if value.is_empty() {
                placeholder.clone()
            } else {
                value.clone()
            };
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .when(value.is_empty(), |words| {
                    words.text_color(colour(theme.t_3))
                })
                .child(shown)
                .into_any_element()
        } else {
            match &kept {
                Kept::Line(state) => super::LineInput::new(state)
                    .spell_check(!self.unchecked)
                    .into_any_element(),
                Kept::Lines(state) => {
                    let focused = state.read(cx).focus_handle(cx).is_focused(window);
                    crate::spelling::follow(state, !self.unchecked, focused, window, cx);
                    Textarea::new(state).into_any_element()
                }
            }
        };

        if self.area {
            super::tabbing::leave_areas(cx);
        }
        let mut field = div()
            .id(self.id.clone())
            .when(self.area, |field| field.key_context(super::tabbing::AREA))
            .role(match (self.combobox, self.area) {
                (true, _) => Role::ComboBox,
                (false, true) => Role::MultilineTextInput,
                (false, false) if self.search => Role::SearchInput,
                (false, false) => Role::TextInput,
            })
            .when(self.combobox, |field| field.aria_expanded(true))
            .when(read_only, |field| field.aria_readonly(true))
            .when_some(name, |field, name| field.aria_label(name))
            .when_some(description, |field, description| {
                field.aria_description(description)
            })
            // A masked field says a bullet for each letter, as Chromium's tree says a password's value.
            .when(!value.is_empty(), |field| {
                field.aria_value(match masked {
                    true => SharedString::from("•".repeat(value.chars().count())),
                    false => value.clone(),
                })
            })
            .when(!placeholder.is_empty(), |field| {
                field.aria_placeholder(placeholder.clone())
            })
            .on_hover({
                let hovered = hovered.clone();
                move |over, window, cx| {
                    if *hovered.read(cx) != *over {
                        hovered.update(cx, |hovered, _| *hovered = *over);
                        window.refresh();
                    }
                }
            })
            .relative()
            .flex()
            .min_w(px(0.))
            // In a row, whose control column is a block, a field is as wide as its letters, as an `inline-block` is:
            // GPUI lays a block's children out as blocks, which would fill it.
            .when(row.is_some(), |field| {
                field.w(px(match self.area {
                    true => AREA_WIDE,
                    false => {
                        let words = input_width(Family::Sans, 20, font, window.scale_factor());
                        words + if large { 24. } else { 20. }
                    }
                }))
            })
            // An area stands on its line's baseline there, what the line has under it left below.
            .when(row.is_some() && self.area, |field| field.mb(px(AREA_UNDER)))
            .rounded(px(7.))
            .bg(colour(if disabled { theme.n_2 } else { theme.paper }))
            .shadow(vec![BoxShadow {
                color: edge,
                offset: gpui_kit::point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(width),
                inset: true,
            }])
            .text_size(px(font))
            .line_height(relative(line))
            .text_color(colour(ink))
            .map(|field| match (self.area, large) {
                (true, _) => field.items_start().px(px(10.)).py(px(AREA_PAD_Y)),
                (false, true) => field
                    .items_center()
                    .h(px(38.))
                    .px(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .tracking(Tracking::Em(-0.01)),
                (false, false) => field.items_center().h(px(30.)).px(px(10.)),
            })
            .when(!disabled, |field| field.cursor_text());
        field.style().refine(&self.style);
        // What it is given to be set in says how wide a letter is, too.
        let mono = field.style().text.font_family == Some(Family::Mono.name());
        let family = if mono { Family::Mono } else { Family::Sans };
        // An area is as tall as its rows, in the type and between the edges it is given.
        let rem = window.rem_size();
        let tall = |rows: usize, style: &StyleRefinement| {
            let pixels = |length: Option<DefiniteLength>| match length {
                Some(DefiniteLength::Absolute(length)) => f32::from(length.to_pixels(rem)),
                _ => 0.,
            };
            let font = pixels(style.text.font_size.map(DefiniteLength::Absolute));
            let line = match style.text.line_height {
                Some(DefiniteLength::Fraction(times)) => font * times,
                line => pixels(line),
            };
            rows as f32 * line + pixels(style.padding.top) + pixels(style.padding.bottom)
        };
        if self.area && self.style.size.height.is_none() {
            let height = tall(rows, field.style());
            field.style().size.height = Some(px(height).into());
        }
        // How tall the person pulled an area holds over its rows, and over what its consumer gives it.
        let grip = self.pulled.then(|| {
            let id = (self.id.clone(), "pulled");
            let pulled = window.use_keyed_state(id, cx, |_, _| Pulled::default());
            let (whole, least) = (tall(rows, field.style()), tall(1, field.style()));
            if let Some(height) = pulled.read(cx).height {
                field.style().size.height = Some(px(height).into());
            }
            pull_grip(pulled, whole, least)
        });
        if !disabled {
            field = kept.read_by(field, window, cx);
        }
        let mut field = field
            .child(TextBaseline { area: self.area })
            .child(
                // As wide as twenty letters unless it is given more or less, as a browser sizes an `<input>`.
                div()
                    .flex()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .min_w(px(0.))
                    .h_full()
                    .when(!self.area, |words| {
                        words.items_center().w(px(input_width(
                            family,
                            20,
                            font,
                            window.scale_factor(),
                        )))
                    })
                    .child(match self.area {
                        true => words,
                        false => Line { words }.into_any_element(),
                    }),
            )
            .children(grip)
            .aria(Aria {
                disabled,
                invalid: invalid || said_invalid,
                has_popup: self.combobox.then_some(crate::aria::HasPopup::Listbox),
                ..Aria::default()
            })
            .focused_by(&kept.focus(cx));
        // What it is painted on, which changes at once: only its ring eases.
        let background = match crate::observe::READS {
            true => (field.style().background.as_ref())
                .and_then(|fill| fill.color())
                .and_then(|background| background.as_solid()),
            false => None,
        };
        // The input's focus is the textbox's, as on the web's input: GPUI puts it on the input under the frame,
        // which has no node of its own (and tracking it here too would make the field two tab stops).
        crate::observe::say(crate::observe::Said {
            focus: Some(kept.focus(cx)),
            background,
            // What a play reads of the `<input>`: a secret one's `type`.
            attrs: masked
                .then(|| ("type".into(), "password".into()))
                .into_iter()
                .chain(self.attrs)
                .collect(),
            ..Default::default()
        });
        field.observe()
    }
}

/// The line a field's text is set in, and where its baseline is in it, at device pixels, by the ascent and descent of
/// a line shaped in the font, which is what the input draws its own by. An `<input>`'s text is centred in it by its
/// font's own height, its ascent and descent, whatever `line-height` it inherits, so `own` gives that for the line;
/// otherwise the line height is the one set.
fn text_line(own: bool, window: &mut Window) -> (Pixels, Pixels) {
    let text = window.text_style();
    let (rem, scale) = (window.rem_size(), window.scale_factor());
    let system = window.text_system();
    let size = text.font_size.to_pixels(rem);
    let shaped = system.shape_line(" ".into(), size, &[text.to_run(1)], None);
    let (ascent, descent) = (shaped.ascent * scale, shaped.descent * scale);
    let line_height = match own {
        true => {
            let (above, below) = rounded_heights(ascent, descent);
            (above + below) / scale
        }
        false => system.layout_line_height(&text, rem, scale),
    };
    (
        line_height,
        baseline_in_line(line_height * scale, ascent, descent) / scale,
    )
}

/// A line's words, set in a line as tall as their font, as Chromium sets an `<input>`'s: centred in the field, they
/// then stand where an input's do, at any height and under any `line-height`.
struct Line {
    words: AnyElement,
}

impl Line {
    fn within<R>(window: &mut Window, draw: impl FnOnce(&mut Window) -> R) -> R {
        let (line_height, _) = text_line(true, window);
        let style = TextStyleRefinement {
            line_height: Some(line_height.into()),
            ..TextStyleRefinement::default()
        };
        window.with_text_style(Some(style), draw)
    }
}

impl Element for Line {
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
        let id = Line::within(window, |window| self.words.request_layout(window, cx));
        (id, ())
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
        Line::within(window, |window| self.words.prepaint(window, cx));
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
        Line::within(window, |window| self.words.paint(window, cx));
    }
}

/// A field's first baseline, said to layout as an `<input>`'s is in CSS: its text's, so a row with
/// `align-items: baseline` stands the words beside a field on the line typed in it. Nothing is drawn: it is a strut of
/// no size, the field's first item, whose baseline is the field's. A line's text is centred in the field, so the strut
/// is centred too and its baseline is the line's from its middle; an area's is its first line's, from its top.
struct TextBaseline {
    area: bool,
}

impl Element for TextBaseline {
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
        _: &mut App,
    ) -> (LayoutId, ()) {
        // An area's first line is set in the area's own line height; a line's in the font's own (`Line`).
        let (line_height, above) = text_line(!self.area, window);
        let baseline = if self.area {
            above
        } else {
            above - line_height / 2.
        };
        let style = Style {
            align_self: Some(if self.area {
                AlignSelf::FlexStart
            } else {
                AlignSelf::Center
            }),
            flex_shrink: 0.,
            ..Style::default()
        };
        let id = window.request_measured_layout(style, move |_, _, window, _| {
            window.report_first_baseline(baseline);
            Size::default()
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// Why a field's value will not do, under it: a small [`Problem`], a step away from it. Give the field the same words
/// as its description ([`Field::description`]).
#[derive(IntoElement)]
pub struct FieldError {
    id: ElementId,
    words: SharedString,
}

impl FieldError {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> FieldError {
        FieldError {
            id: id.into(),
            words: words.into(),
        }
    }
}

impl RenderOnce for FieldError {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Problem::new(self.id, self.words)
            .size(ProblemSize::Small)
            .mt(px(4.))
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{EntityInputHandler as _, IntoElement, ParentElement, Styled, div, px};

    use super::*;
    use crate::{
        css::El,
        harness::{app, frame, keys, open},
    };

    /// Tab leaves a field of several lines for the next, and Shift-Tab goes back, its words as they were.
    #[test]
    fn tab_leaves_an_area() {
        let said: Rc<RefCell<[SharedString; 2]>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let said = said.clone();
            move |_, _| {
                let (prompt, name) = (said.clone(), said.clone());
                div()
                    .child(
                        Field::area("prompt")
                            .on_change(move |now, _, _| prompt.borrow_mut()[0] = now.clone()),
                    )
                    .child(
                        Field::new("name")
                            .on_change(move |now, _, _| name.borrow_mut()[1] = now.clone()),
                    )
                    .into_any_element()
            }
        });
        keys("tab", cx);
        cx.simulate_input("a");
        keys("tab", cx);
        cx.simulate_input("b");
        keys("shift-tab", cx);
        cx.simulate_input("c");
        assert_eq!(*said.borrow(), ["ac", "b"]);
    }

    /// A field says its words as they are composed, as an `<input>` does, once more where they are given up, and not
    /// again for what was picked where it is what was already said.
    #[test]
    fn a_field_says_what_is_composed() {
        type Line = Entity<gpui_kit::base::input::InputState>;
        let said: Rc<RefCell<Vec<SharedString>>> = Rc::default();
        let line: Rc<RefCell<Option<Line>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let (said, line) = (said.clone(), line.clone());
            move |window, cx| {
                *line.borrow_mut() = Some(Field::state("name", window, cx));
                let said = said.clone();
                Field::new("name")
                    .on_change(move |now, _, _| said.borrow_mut().push(now.clone()))
                    .into_any_element()
            }
        });
        let line = line.borrow().clone().expect("the field's line");
        let compose = |words: &str, cx: &mut gpui_kit::VisualTestContext| {
            line.update_in(cx, |line, window, cx| {
                line.replace_and_mark_text_in_range(None, words, None, window, cx)
            });
            frame(cx);
        };
        compose("に", cx);
        compose("にほ", cx);
        line.update_in(cx, |line, window, cx| {
            line.replace_text_in_range(None, "にほ", window, cx)
        });
        frame(cx);
        assert_eq!(*said.borrow(), ["に", "にほ"]);
        compose("ん", cx);
        compose("", cx);
        line.update_in(cx, |line, window, cx| {
            line.replace_text_in_range(None, "a", window, cx)
        });
        frame(cx);
        assert_eq!(said.borrow()[2..], ["にほん", "にほ", "にほa"]);
    }

    /// Given again on its own value it is controlled: what is typed stays, and what its owner says next takes its place;
    /// and it is held and let go of as its owner says.
    #[test]
    fn a_controlled_field_holds_what_its_owner_says() {
        let value: Rc<RefCell<SharedString>> = Rc::default();
        let held = Rc::new(Cell::new(false));
        let mut app = app();
        let cx = open(&mut app, {
            let (value, held) = (value.clone(), held.clone());
            move |_, _| {
                let (now, said) = (value.borrow().clone(), value.clone());
                Field::new("token")
                    .default_value(now.to_string())
                    .given_again_on(now)
                    .read_only(held.get())
                    .focus_when(Rc::new(Cell::new(true)))
                    .on_change(move |now, _, _| *said.borrow_mut() = now.clone())
                    .into_any_element()
            }
        });
        cx.simulate_input("ghp_12");
        keys("left", cx);
        cx.simulate_input("x");
        assert_eq!(shown(cx).as_deref(), Some("ghp_1x2"));
        *value.borrow_mut() = SharedString::default();
        assert_eq!(shown(cx), None);
        *value.borrow_mut() = "found".into();
        assert_eq!(shown(cx).as_deref(), Some("found"));
        held.set(true);
        frame(cx);
        cx.simulate_input("no");
        assert_eq!(shown(cx).as_deref(), Some("found"));
        held.set(false);
        frame(cx);
        cx.simulate_input("!");
        assert_eq!(value.borrow().as_ref(), "found!");
    }

    /// Focused as it appears, what it holds is chosen whole: to type over, or, in one that is only read, to copy.
    #[test]
    fn what_a_field_holds_is_chosen_whole_as_it_takes_the_focus() {
        for read_only in [false, true] {
            let mut app = app();
            let asked = Rc::new(Cell::new(true));
            let line = Rc::new(RefCell::new(None));
            let kept = line.clone();
            let cx = open(&mut app, move |window, cx| {
                *kept.borrow_mut() = Some(Field::state("path", window, cx));
                Field::new("path")
                    .default_value("/home/me")
                    .read_only(read_only)
                    .focus_when(asked.clone())
                    .selects_on_focus()
                    .into_any_element()
            });
            for _ in 0..3 {
                frame(cx);
            }
            let line = line.borrow().clone().unwrap();
            let chosen = cx.read(|cx| line.read(cx).selected_range());
            assert_eq!(chosen, 0..8, "read only: {read_only}");
        }
    }

    /// Draws a field, putting in its line what the parent says before it is drawn and again after.
    #[derive(IntoElement)]
    struct Naming {
        name: Rc<RefCell<SharedString>>,
    }

    impl RenderOnce for Naming {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
            let name = self.name.borrow().clone();
            let line = Field::state("name", window, cx);
            if line.read(cx).value() != name {
                line.update(cx, |line, cx| line.set_value(name, window, cx));
            }
            Field::new("name")
                .aria_label("Name")
                .placeholder("None yet")
        }
    }

    /// A text area's rows run to its padding's edge, as a browser's do, and its placeholder wraps as its text would.
    #[test]
    fn an_areas_rows_run_to_its_edge() {
        // Kerned, it is narrower than its letters add up to.
        const WORDS: &str =
            "How you like agents to work and talk with you: the language to write in";
        let mut app = app();
        let held = Rc::new(RefCell::new(SharedString::default()));
        let given = held.clone();
        let wide = Rc::new(Cell::new(1000.));
        let width = wide.clone();
        let cx = open(&mut app, move |_, _| {
            // One of its own for each value, which it takes when it is first drawn.
            let words = given.borrow().clone();
            div()
                .w(px(width.get()))
                .child(
                    Field::area(words.clone())
                        .aria_label("Words")
                        .default_value(words)
                        .placeholder(WORDS),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        let rows = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| window.refresh());
            frame(cx);
            cx.update(|window, _| crate::observe::painted_text(window))
                .iter()
                .map(|line| (line.text.to_string(), f32::from(line.bounds.size.width)))
                .collect::<Vec<_>>()
        };
        for words in [WORDS, ""] {
            *held.borrow_mut() = words.into();
            wide.set(1000.);
            let whole = rows(cx);
            assert_eq!(whole.len(), 1, "{whole:?}");
            // Its hairline and its 9px padding, either side.
            wide.set(whole[0].1.ceil() + 20.);
            assert_eq!(rows(cx).len(), 1, "{words:?}");
            wide.set(whole[0].1.floor() + 19.);
            assert_eq!(rows(cx).len(), 2, "{words:?}");
        }
    }

    /// An area is pulled taller by its corner, wherever the pointer goes meanwhile, and never shorter than a line.
    #[cfg(feature = "test-support")]
    #[test]
    fn an_area_is_pulled_by_its_corner() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(Field::area("notes").aria_label("Notes").rows(3))
                .into_any_element()
        });
        let tall = |cx: &mut gpui_kit::VisualTestContext| crate::harness::nodes(cx)[0].bounds;
        let before = tall(cx);
        let grip = before.bottom_right() - gpui_kit::point(px(4.), px(4.));
        let none = gpui_kit::Modifiers::default();
        let left = gpui_kit::MouseButton::Left;
        cx.simulate_mouse_down(grip, left, none);
        cx.simulate_mouse_move(grip + gpui_kit::point(px(90.), px(40.)), left, none);
        frame(cx);
        assert_eq!(tall(cx).size.height, before.size.height + px(40.));
        cx.simulate_mouse_move(grip - gpui_kit::point(px(0.), px(400.)), left, none);
        frame(cx);
        assert_eq!(tall(cx).size.height, px(SIZE * AREA_LINE + AREA_PAD_Y * 2.));
        cx.simulate_mouse_up(grip, left, none);
        cx.simulate_mouse_move(grip, None, none);
        frame(cx);
        assert_eq!(tall(cx).size.height, px(SIZE * AREA_LINE + AREA_PAD_Y * 2.));
    }

    /// In the type and between the edges its consumer gives it, an area is as tall as its rows are there (the box a line of a
    /// diff is commented in).
    #[test]
    fn an_area_is_as_tall_as_its_rows_in_its_own_type() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Field::area("notes")
                .aria_label("Notes")
                .rows(2)
                .text_size(px(14.))
                .line_height(relative(1.5))
                .p(px(3.))
                .into_any_element()
        });
        let tall = crate::harness::nodes(cx)[0].bounds.size.height;
        assert_eq!(tall, px(2. * 14. * 1.5 + 6.));
    }

    /// An area holds to its longest as a line does, as a browser's `maxLength` on a `<textarea>` does.
    #[test]
    fn an_area_stops_at_its_longest() {
        let mut app = app();
        let held = Rc::new(RefCell::new(SharedString::default()));
        let typed = held.clone();
        let cx = open(&mut app, move |_, _| {
            let typed = typed.clone();
            Field::area("notes")
                .aria_label("Notes")
                .max_length(3)
                .on_change(move |value, _, _| *typed.borrow_mut() = value.clone())
                .into_any_element()
        });
        keys("tab", cx);
        cx.simulate_input("abcde");
        frame(cx);
        assert_eq!(held.borrow().as_ref(), "abc");
    }

    /// A field in a line and one in an area, holding `words` and at most three letters: what it was last told to hold, its
    /// words typed to and given back.
    fn of_three<'a>(
        area: bool,
        words: &str,
        app: &'a mut gpui_kit::TestAppContext,
    ) -> (
        Rc<RefCell<SharedString>>,
        &'a mut gpui_kit::VisualTestContext,
    ) {
        let held = Rc::new(RefCell::new(SharedString::from(words.to_owned())));
        let given = held.clone();
        let cx = open(app, move |_, _| {
            let typed = given.clone();
            let field = match area {
                true => Field::area("name"),
                false => Field::new("name"),
            };
            let field = field
                .aria_label("Name")
                .default_value(given.borrow().to_string())
                .max_length(3)
                .on_change(move |value, window, _| {
                    *typed.borrow_mut() = value.clone();
                    window.refresh();
                });
            div().w(px(300.)).child(field).into_any_element()
        });
        keys("tab", cx);
        keys("end", cx);
        (held, cx)
    }

    fn shown(cx: &mut gpui_kit::VisualTestContext) -> Option<String> {
        frame(cx);
        (crate::harness::nodes(cx).into_iter())
            .find_map(|node| node.node.value().map(|value| value.to_string()))
    }

    /// Full, it takes no more, though it is drawn with a letter too many before its change is heard: letters that come in
    /// one update, a frame drawn after each.
    #[test]
    fn a_letter_past_the_longest_is_never_held() {
        for area in [false, true] {
            let mut app = app();
            let (held, cx) = of_three(area, "nn", &mut app);
            cx.update(|window, cx| {
                for letter in ["a", "b"] {
                    let key = gpui_kit::Keystroke {
                        key: letter.into(),
                        key_char: Some(letter.into()),
                        ..Default::default()
                    };
                    window.dispatch_keystroke(key, cx);
                    window.refresh();
                    window.draw(cx).clear(cx);
                }
            });
            assert_eq!(shown(cx).as_deref(), Some("nna"), "area {area}");
            assert_eq!(held.borrow().as_ref(), "nna", "area {area}");
        }
    }

    /// Given longer than it may be, it can be shortened, and takes nothing until it is short enough.
    #[test]
    fn one_given_too_long_is_only_shortened() {
        for area in [false, true] {
            let mut app = app();
            let (held, cx) = of_three(area, "abcde", &mut app);
            for (key, holds) in [
                ("x", "abcde"),
                ("end", "abcde"),
                ("backspace", "abcd"),
                ("backspace", "abc"),
                ("backspace", "ab"),
                ("x", "abx"),
            ] {
                match key {
                    "x" => cx.simulate_input(key),
                    key => keys(key, cx),
                }
                assert_eq!(shown(cx).as_deref(), Some(holds), "{key}, area {area}");
            }
            assert_eq!(held.borrow().as_ref(), "abx", "area {area}");
        }
    }

    /// What it says where it holds nothing follows the field, as an attribute given anew does on the web.
    #[test]
    fn a_placeholder_that_changes_shows() {
        let mut app = app();
        let says = Rc::new(RefCell::new("Find a task"));
        let given = says.clone();
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(300.))
                .child(Field::new("find").placeholder(*given.borrow()))
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        for shown in ["Find a task", "Find an action"] {
            *says.borrow_mut() = shown;
            cx.update(|window, _| window.refresh());
            frame(cx);
            let painted = cx.update(|window, _| crate::observe::painted_text(window));
            assert!(painted.iter().any(|line| line.text.as_ref() == shown));
        }
    }

    /// The line a parent asks for is the one the field draws: what it puts there shows, first drawn or later, and the
    /// placeholder the field says shows where it holds nothing.
    #[test]
    fn a_line_asked_for_is_the_one_drawn() {
        let mut app = app();
        let name = Rc::new(RefCell::new(SharedString::from("kestrel")));
        let given = name.clone();
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(300.))
                .child(Naming {
                    name: given.clone(),
                })
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        for shown in ["kestrel", "merlin", ""] {
            *name.borrow_mut() = shown.into();
            cx.update(|window, _| window.refresh());
            frame(cx);
            let painted: Vec<String> = cx
                .update(|window, _| crate::observe::painted_text(window))
                .iter()
                .map(|line| line.text.to_string())
                .collect();
            let says = if shown.is_empty() { "None yet" } else { shown };
            assert!(
                painted.iter().any(|line| line == says),
                "{says}: {painted:?}"
            );
        }
    }

    /// A field's first baseline is its text's, as an `<input>`'s is: a row with `align-items: baseline` stands the
    /// words beside a field on the line typed in it, whatever the field's height, and an area's on its first line.
    #[test]
    fn a_field_stands_on_its_texts_baseline() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            let row = |id: &'static str, words: &'static str, field: AnyElement| {
                El::new()
                    .id(id)
                    .style("display", "flex")
                    .style("align-items", "baseline")
                    .style("gap", "8px")
                    .child(El::new().style("font-size", "20px").text(words))
                    .element(field)
            };
            div()
                .w(px(500.))
                .child(row(
                    "line",
                    "Beside",
                    Field::new("field")
                        .aria_label("Title")
                        .default_value("Typed")
                        .h(px(24.))
                        .render(window, cx)
                        .into_any_element(),
                ))
                .child(row(
                    "tall",
                    "Tall",
                    Field::new("large")
                        .aria_label("Name")
                        .size(FieldSize::Large)
                        .default_value("Named")
                        .render(window, cx)
                        .into_any_element(),
                ))
                .child(row(
                    "lines",
                    "Above",
                    Field::area("area")
                        .aria_label("Body")
                        .default_value("First")
                        .w(px(200.))
                        .render(window, cx)
                        .into_any_element(),
                ))
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted = cx.update(|window, _| crate::observe::painted_text(window));
        let scale = cx.update(|window, _| window.scale_factor());
        let baseline_of = |words: &str| -> f32 {
            let line = (painted.iter())
                .find(|line| &*line.text == words)
                .unwrap_or_else(|| panic!("no {words:?} in {painted:?}"));
            let top = ((f32::from(line.bounds.origin.y) * scale * 64.).round() / 64. + 0.5).floor()
                / scale;
            let (height, ascent, descent) = (line.bounds.size.height, line.ascent, line.descent);
            top + f32::from(baseline_in_line(
                height * scale,
                ascent * scale,
                descent * scale,
            )) / scale
        };
        for (words, typed) in [("Beside", "Typed"), ("Tall", "Named"), ("Above", "First")] {
            let (beside, text) = (baseline_of(words), baseline_of(typed));
            assert!(
                (beside - text).abs() <= 1. / scale,
                "{words:?} stands at {beside}, the field's {typed:?} at {text}: {painted:?}"
            );
        }
    }
}

#[cfg(test)]
mod first_invalid_tests {
    use gpui_kit::{Context, IntoElement, Render, TestAppContext, Window, div};

    use super::*;
    use crate::{Appearance, Theme, primitives::Provide};

    struct Two {
        first: FirstInvalid,
    }

    impl Render for Two {
        fn render(&mut self, _: &mut Window, _: &mut Context<Two>) -> impl IntoElement {
            Provide::new(
                Rc::new(self.first.clone()),
                div()
                    .child(Field::new("name"))
                    .child(Field::new("prompt").invalid(true))
                    .child(Field::new("where").invalid(true)),
            )
        }
    }

    #[gpui_kit::test]
    fn focus_goes_to_the_first_field_that_lacks_something_and_only_as_asked(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_kit::base::init(cx);
            Theme::set(Appearance::Light, cx);
        });
        let first = FirstInvalid::default();
        let asks = first.clone();
        let (_, cx) = cx.add_window_view(|_, _| Two { first });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.focused(cx).is_none());
            asks.0.set(true);
            window.refresh();
            window.draw(cx).clear(cx);
            assert!(window.focused(cx).is_some());
            assert!(!asks.0.get());
        });
    }
}
