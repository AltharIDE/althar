//! `primitives/Field`: one line of text to type (`Field`), several (`FieldArea`), and why what's in one will not do
//! (`FieldError`).

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, BoxShadow, ElementId, Entity, Focusable as _, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Refineable, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Subscription, Window,
    base::input::{Input, InputEditorStyle, InputEvent, InputState, Textarea, TextareaState},
    div,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{eased, eased_number},
    forced::{self, Forced, Kind},
    observe::Observe as _,
    primitives::{
        Problem, ProblemSize, dialog::submit_form, form_row::RowName, handlers::Then,
        provide::provided,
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
/// How wide a field is, in its font's size: Chromium's `<input>` is twenty of the font's average letters wide, and
/// Inter's at 12.5px makes 187px.
const LETTERS: f32 = 187. / 12.5;
/// `.area { padding: 7px 10px }`.
const AREA_PAD_Y: f32 = 7.;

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
    /// Whether it finds in a list it opened, as a `combobox` does.
    combobox: bool,
    /// What is typed is hidden, as a password's is.
    masked: bool,
    /// It can be read and copied, not changed (`readOnly`).
    read_only: bool,
    /// It finds in what is under it (`type="search"`).
    search: bool,
    description: Option<SharedString>,
    on_change: Option<ChangeHandler>,
    on_secondary_enter: Option<Then>,
    focus_when: Option<Rc<Cell<bool>>>,
    forced: Forced,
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
    /// CSS lets the person pull it longer by its corner (`resize: vertical`); GPUI has no such grip, so an area is as
    /// tall as its rows.
    pub fn area(id: impl Into<ElementId>) -> Field {
        Field::made(id.into(), true)
    }

    fn made(id: ElementId, area: bool) -> Field {
        Field {
            id,
            props: FieldProps::default(),
            area,
            combobox: false,
            masked: false,
            read_only: false,
            search: false,
            description: None,
            on_change: None,
            on_secondary_enter: None,
            focus_when: None,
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

    /// What it holds can be read and copied, not changed, as an `<input readOnly>`; said from when it is first
    /// drawn.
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

    /// An area's height, in lines.
    pub fn rows(mut self, rows: usize) -> Field {
        self.props.rows = Some(rows);
        self
    }

    /// The line the field `id` keeps (gpui-base's `InputState`), for a consumer that focuses it, selects what it
    /// holds, sets it or hears it go, as a `ref` lets the web's: the same one the field draws, made here first if the
    /// field hasn't been drawn yet.
    pub fn state(
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<InputState> {
        window.use_keyed_state((id.into(), "line"), cx, |window, cx| {
            InputState::new(window, cx)
        })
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

    /// Focus goes into it as it is next drawn after `asked` is set, as the web's `ref.current.focus()`; drawing it puts
    /// `asked` back.
    pub fn focus_when(mut self, asked: Rc<Cell<bool>>) -> Field {
        self.focus_when = Some(asked);
        self
    }
}

impl Styled for Field {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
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

    /// The input's focus: what the field takes.
    fn focus(&self, cx: &App) -> gpui_kit::FocusHandle {
        match self {
            Kept::Line(state) => state.read(cx).focus_handle(cx),
            Kept::Lines(state) => state.read(cx).focus_handle(cx),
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
        let disabled = self.props.disabled;
        let invalid = self.props.invalid;
        let rows = self.props.rows.unwrap_or(5);
        let font = if large { LARGE } else { SIZE };
        let line = if self.area { AREA_LINE } else { LINE };

        let placeholder = SharedString::from(self.props.placeholder.clone().unwrap_or_default());
        let default = self.props.default_value.clone();
        let masked = self.masked && !self.area;
        let read_only = self.read_only && !self.area;
        let kept = if self.area {
            Kept::Lines(
                window.use_keyed_state((self.id.clone(), "area"), cx, |window, cx| {
                    let mut area = TextareaState::new(window, cx)
                        .rows(rows)
                        .placeholder(placeholder.clone());
                    if let Some(value) = default {
                        area = area.default_value(value);
                    }
                    area
                }),
            )
        } else {
            Kept::Line(
                window.use_keyed_state((self.id.clone(), "line"), cx, |window, cx| {
                    let mut input = InputState::new(window, cx)
                        .placeholder(placeholder.clone())
                        .masked(masked);
                    if let Some(value) = default {
                        input = input.default_value(value);
                    }
                    if read_only {
                        input.set_readonly(true, cx);
                    }
                    input
                }),
            )
        };
        kept.update(
            &InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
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
        listening.update(cx, |listening, _| {
            listening.on_change = self.on_change.clone();
            listening.submit = submit;
            listening.secondary = self.on_secondary_enter.clone();
        });
        if listening.read(cx).subscription.is_none() {
            let handler = listening.downgrade();
            let on_change = move |value: SharedString, window: &mut Window, cx: &mut App| {
                let on_change = handler
                    .upgrade()
                    .and_then(|listening| listening.read(cx).on_change.clone());
                if let Some(on_change) = on_change {
                    on_change(&value, window, cx);
                }
            };
            let handler = listening.downgrade();
            let subscription = match &kept {
                // Enter in a line submits the form it is in, as an `<input>`'s does.
                Kept::Line(state) => {
                    window.subscribe(state, cx, move |state, event, window, cx| match event {
                        InputEvent::Change => on_change(state.read(cx).value(), window, cx),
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
                        InputEvent::Change => on_change(state.read(cx).value(), window, cx),
                        InputEvent::PressEnter {
                            secondary: true, ..
                        } => {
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
                listening.subscription = Some(subscription)
            });
        }

        if let Some(asked) = &self.focus_when
            && asked.replace(false)
            && !disabled
        {
            kept.focus(cx).focus(window, cx);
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
                Kept::Line(state) => Input::new(state).into_any_element(),
                Kept::Lines(state) => Textarea::new(state).into_any_element(),
            }
        };

        let mut field = div()
            .id(self.id.clone())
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
            .when(row.is_some() && !self.area, |field| {
                field.w(px(LETTERS * font + if large { 24. } else { 20. }))
            })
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
            .line_height(px(font * line))
            .text_color(colour(ink))
            .map(|field| match (self.area, large) {
                (true, _) => field
                    .items_start()
                    .px(px(10.))
                    .py(px(AREA_PAD_Y))
                    .h(px(rows as f32 * SIZE * AREA_LINE + AREA_PAD_Y * 2.)),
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
        let field = field
            .child(
                // As wide as twenty letters unless it is given more or less, as a browser sizes an `<input>`.
                div()
                    .flex()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .min_w(px(0.))
                    .h_full()
                    .when(!self.area, |words| {
                        words.items_center().w(px(LETTERS * font))
                    })
                    .child(words),
            )
            .aria(Aria {
                disabled,
                invalid,
                has_popup: self.combobox.then_some(crate::aria::HasPopup::Listbox),
                ..Aria::default()
            });
        // The input's focus is the textbox's, as on the web's input: GPUI puts it on the input under the frame,
        // which has no node of its own (and tracking it here too would make the field two tab stops).
        crate::observe::say(crate::observe::Said {
            focus: Some(kept.focus(cx)),
            ..Default::default()
        });
        field.observe()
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
