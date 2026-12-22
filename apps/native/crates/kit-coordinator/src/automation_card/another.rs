//! What is set in place under When: days and a time of the person's own, or a label for the choice that asks one.
//! Escape puts either away, and goes no further.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, State, el},
    forced::{self, Kind},
    primitives::{
        Button, ButtonSize, Field, FieldError, Form, LinkButton, Pressable, Provide, after_frame,
    },
};
use althar_words::types::AutomationCardText;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::{Act, ActWith, AutomationTime, STYLES, contents, named};

static FIELD: Module = Module::new("primitives/Field/Field.module.css");

/// The `li` that holds it, its Escape its own, not a panel's round it.
fn another(id: &ElementId, cancel: Act) -> El {
    el(&STYLES, "another")
        .tag("li")
        .attr("data-own-escape", "")
        .on(div()
            .id(named(id, "another"))
            .role(Role::ListItem)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cancel(window, cx);
                }
            }))
        .observed()
}

/// Cancel, and Done.
fn end(id: &ElementId, t: &AutomationCardText, cancel: Act, set: Act) -> El {
    el(&STYLES, "anotherEnd")
        .tag("span")
        .element(
            LinkButton::new(named(id, "cancel"), t.cancel)
                .on_click(move |_, window, cx| cancel(window, cx)),
        )
        .element(
            Button::new(named(id, "set"), t.set)
                .size(ButtonSize::Small)
                .on_click(move |_, window, cx| set(window, cx)),
        )
}

fn error(id: &ElementId, words_of: &'static str) -> El {
    el(&STYLES, "anotherError")
        .tag("span")
        .element(FieldError::new(named(id, "error"), words_of))
}

#[derive(Default)]
struct Chosen {
    days: Vec<u8>,
    at: Time,
    missing: bool,
    mounted: bool,
}

/// A toggle for each day, the time, and Done.
pub(super) struct AnotherTime {
    pub id: ElementId,
    pub start: AutomationTime,
    pub on_set: ActWith<AutomationTime>,
    pub on_cancel: Act,
    pub text: AutomationCardText,
}

impl AnotherTime {
    pub(super) fn el(self, window: &mut Window, cx: &mut App) -> El {
        let (id, t) = (self.id, self.text);
        let start = self.start;
        let state = window.use_keyed_state(named(&id, "chosen"), cx, |_, _| Chosen {
            days: start.days.clone(),
            at: Time::read(&start.at),
            ..Chosen::default()
        });
        let first = window.use_keyed_state(named(&id, "first"), cx, |_, cx| cx.focus_handle());
        let first: FocusHandle = first.read(cx).clone().tab_stop(true);
        if !state.read(cx).mounted {
            state.update(cx, |chosen, _| chosen.mounted = true);
            let first = first.clone();
            after_frame(window, cx, move |window, cx| first.focus(window, cx));
        }
        let (days, missing) = {
            let chosen = state.read(cx);
            (chosen.days.clone(), chosen.missing)
        };

        let mut group = el(&STYLES, "days")
            .on(div()
                .id(named(&id, "days"))
                .role(Role::Group)
                .aria_label(t.days)
                .when(missing, |group| group.aria_description(t.no_days)))
            .observed();
        for (i, (short, long)) in t.day_short.iter().zip(t.day_names).enumerate() {
            let day = i as u8 + 1;
            let on = days.contains(&day);
            let state = state.clone();
            let (root, pointer) = Pressable {
                pressed: Some(on),
                focus: (i == 0).then(|| first.clone()),
                on_click: Some(Rc::new(move |_, window, cx| {
                    state.update(cx, |chosen, cx| {
                        toggle(&mut chosen.days, day);
                        if !chosen.days.is_empty() {
                            chosen.missing = false;
                        }
                        cx.notify();
                    });
                    window.refresh();
                })),
                ..Pressable::new(
                    named(&id, format!("day-{day}")),
                    SharedString::from(*long),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            group = group.child(
                el(&STYLES, "day")
                    .tag("button")
                    .attr("type", "button")
                    .attr("aria-pressed", if on { "true" } else { "false" })
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .text(*short),
            );
        }

        let set: Act = {
            let (state, on_set, first) = (state.clone(), self.on_set, first.clone());
            Rc::new(move |window, cx| {
                let (days, at) = {
                    let chosen = state.read(cx);
                    (chosen.days.clone(), chosen.at.value())
                };
                if days.is_empty() {
                    state.update(cx, |chosen, cx| {
                        chosen.missing = true;
                        cx.notify();
                    });
                    first.focus(window, cx);
                    window.refresh();
                    return;
                }
                if let Some(at) = at {
                    on_set(
                        AutomationTime {
                            days,
                            at: at.into(),
                        },
                        window,
                        cx,
                    );
                }
            })
        };

        another(&id, self.on_cancel.clone())
            .child(group)
            .child(
                el(&STYLES, "at")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(t.at),
            )
            .child(contents(time_field(&id, t.time, &state, window, cx)))
            .child(end(&id, &t, self.on_cancel, set))
            .when(missing, |li| li.child(error(&id, t.no_days)))
    }
}

/// The days with `day` on or off, in their order.
pub(super) fn toggle(days: &mut Vec<u8>, day: u8) {
    if days.contains(&day) {
        days.retain(|one| *one != day);
    } else {
        days.push(day);
        days.sort_unstable();
    }
}

/// A time as its two segments are typed: hours and minutes, each empty until it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Time {
    pub hours: Option<u8>,
    pub minutes: Option<u8>,
    /// The segment the keys go to: 0 the hours, 1 the minutes.
    pub segment: usize,
    /// The first digit typed in the segment, waiting for its second.
    pub typed: Option<u8>,
    /// Both segments are selected (⌘A), so Backspace empties the whole of it.
    pub all: bool,
}

impl Time {
    pub(super) fn read(at: &str) -> Time {
        let mut parts = at.split(':').map(|part| part.parse::<u8>().ok());
        Time {
            hours: parts.next().flatten().filter(|h| *h < 24),
            minutes: parts.next().flatten().filter(|m| *m < 60),
            ..Time::default()
        }
    }

    /// `HH:MM`, or nothing while a segment is empty, as an input's `value` is.
    pub(super) fn value(&self) -> Option<String> {
        Some(format!("{:02}:{:02}", self.hours?, self.minutes?))
    }

    fn most(&self) -> u8 {
        if self.segment == 0 { 23 } else { 59 }
    }

    fn set(&mut self, value: Option<u8>) {
        match self.segment {
            0 => self.hours = value,
            _ => self.minutes = value,
        }
    }

    fn held(&self) -> Option<u8> {
        match self.segment {
            0 => self.hours,
            _ => self.minutes,
        }
    }

    pub(super) fn select_all(&mut self) {
        self.all = true;
        self.go(0);
    }

    fn go(&mut self, segment: usize) {
        self.segment = segment;
        self.typed = None;
    }

    /// What a key does, as Chromium's segments take it; `false` where it is none of theirs.
    pub(super) fn key(&mut self, key: &str) -> bool {
        let all = std::mem::take(&mut self.all);
        match key {
            "backspace" | "delete" if all => {
                *self = Time::default();
            }
            "left" => self.go(0),
            "right" => self.go(1),
            ":" => self.go(1),
            "up" | "down" => {
                let (most, up) = (self.most(), key == "up");
                let next = match self.held() {
                    None => Some(if up { 0 } else { most }),
                    Some(at) if up => Some(if at >= most { 0 } else { at + 1 }),
                    Some(at) => Some(if at == 0 { most } else { at - 1 }),
                };
                self.typed = None;
                self.set(next);
            }
            "backspace" | "delete" => {
                self.typed = None;
                self.set(None);
            }
            digit => {
                let Some(digit) = digit
                    .parse::<u8>()
                    .ok()
                    .filter(|d| *d < 10 && digit.len() == 1)
                else {
                    return false;
                };
                // What is typed into an empty field starts at the hours.
                if all || (self.hours.is_none() && self.minutes.is_none() && self.typed.is_none()) {
                    self.segment = 0;
                }
                match self.typed.take() {
                    Some(first) => {
                        self.set(Some((first * 10 + digit).min(self.most())));
                        self.go(1);
                    }
                    None => {
                        self.set(Some(digit));
                        // A first digit no second could follow is the segment's whole.
                        if digit * 10 > self.most() {
                            self.go(1);
                        } else {
                            self.typed = Some(digit);
                        }
                    }
                }
            }
        }
        true
    }
}

/// The time, in a field as the kit's: two segments, the one the keys go to selected.
fn time_field(
    id: &ElementId,
    name: &'static str,
    state: &Entity<Chosen>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let focus = window.use_keyed_state(named(id, "time-focus"), cx, |_, cx| cx.focus_handle());
    let focus = focus.read(cx).clone().tab_stop(true);
    let time = state.read(cx).at;
    let focused = focus.is_focused(window);
    let value = time.value();
    let segment = |at: usize, held: Option<u8>| {
        let state = state.clone();
        let focus = focus.clone();
        El::new()
            .tag("span")
            .on(div().id(named(id, format!("segment-{at}"))).on_mouse_down(
                gpui_kit::MouseButton::Left,
                move |_, window, cx| {
                    state.update(cx, |chosen, _| {
                        chosen.at.all = false;
                        chosen.at.go(at);
                    });
                    focus.focus(window, cx);
                    window.prevent_default();
                    window.refresh();
                },
            ))
            .when(focused && time.segment == at, |segment| {
                segment.style("background", "var(--selection)")
            })
            .text(held.map_or_else(|| "--".to_owned(), |held| format!("{held:02}")))
    };
    let typing = state.clone();
    let host = div()
        .id(named(id, "time"))
        .role(Role::TimeInput)
        .aria_label(name)
        .when_some(value, |host, value| host.aria_value(value))
        .track_focus(&focus)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let key = &event.keystroke;
            if key.modifiers.secondary(cx) && key.key == "a" {
                typing.update(cx, |chosen, _| chosen.at.select_all());
                cx.stop_propagation();
                window.refresh();
                return;
            }
            if key.modifiers.control || key.modifiers.platform || key.modifiers.alt {
                return;
            }
            let typed = key.key_char.clone().filter(|typed| typed == ":");
            let pressed = typed.as_deref().unwrap_or(&key.key);
            let mut next = typing.read(cx).at;
            if next.key(pressed) {
                typing.update(cx, |chosen, _| chosen.at = next);
                window.refresh();
                cx.stop_propagation();
            }
        });
    El::new()
        .style("display", "contents")
        .child(
            el(&FIELD, "field default")
                .class(&STYLES, "time")
                .tag("input")
                .style("display", "flex")
                .style("align-items", "center")
                .state(State::Focus, focused)
                .on(host)
                .observed()
                .child(segment(0, time.hours))
                .child(El::new().tag("span").text(":"))
                .child(segment(1, time.minutes)),
        )
        .into_any_element()
}

#[derive(Default)]
struct Labelled {
    label: SharedString,
    missing: bool,
    mounted: bool,
}

/// The label, and Done.
pub(super) struct AnotherLabel {
    pub id: ElementId,
    pub start: SharedString,
    pub on_set: ActWith<SharedString>,
    pub on_cancel: Act,
    pub text: AutomationCardText,
}

impl AnotherLabel {
    pub(super) fn el(self, window: &mut Window, cx: &mut App) -> El {
        let (id, t) = (self.id, self.text);
        let start = self.start;
        let state = window.use_keyed_state(named(&id, "labelled"), cx, |_, _| Labelled {
            label: start.clone(),
            ..Labelled::default()
        });
        let focus = window.use_keyed_state(named(&id, "focus"), cx, |_, _| {
            Rc::new(std::cell::Cell::new(false))
        });
        let focus = focus.read(cx).clone();
        if !state.read(cx).mounted {
            state.update(cx, |labelled, _| labelled.mounted = true);
            focus.set(true);
        }
        let missing = state.read(cx).missing;
        let set: Act = {
            let (state, on_set, focus) = (state.clone(), self.on_set, focus.clone());
            Rc::new(move |window, cx| {
                let label = state.read(cx).label.trim().to_owned();
                if label.is_empty() {
                    state.update(cx, |labelled, cx| {
                        labelled.missing = true;
                        cx.notify();
                    });
                    focus.set(true);
                    window.refresh();
                    return;
                }
                on_set(label.into(), window, cx);
            })
        };
        let typing = state.clone();
        let mut field = Field::new(named(&id, "field"))
            .default_value(start.to_string())
            .aria_label(t.label)
            .placeholder(t.label)
            .max_length(100)
            .invalid(missing)
            .focus_when(focus)
            .on_change(move |value, window, cx| {
                typing.update(cx, |labelled, cx| {
                    labelled.label = value.clone();
                    if !value.trim().is_empty() {
                        labelled.missing = false;
                    }
                    cx.notify();
                });
                window.refresh();
            })
            .flex_grow(1.)
            .flex_basis(px(0.))
            .min_w(px(140.))
            .max_w(px(240.));
        if missing {
            field = field.description(t.no_label);
        }
        // Enter in the field sets it, as its `onKeyDown` does.
        let field = Provide::new(Rc::new(Form::new(set.clone())), field.into_any_element());
        another(&id, self.on_cancel.clone())
            .element(field)
            .child(end(&id, &t, self.on_cancel, set))
            .when(missing, |li| li.child(error(&id, t.no_label)))
    }
}
