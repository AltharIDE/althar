//! `primitives/Select`: one value from a list, in a field that opens the list. As Radix's select (`position="popper"`):
//! the list opens under the field, 4px from it, at least as wide as it, on the value chosen; the arrows, Home and End
//! move in it, and letters typed find an option by what it is called (on the closed field they choose it at once).
//! A press on the field opens it as the button goes down, and the press's own release chooses only once the pointer has
//! moved more than 10px; Enter, Space or a release on an option chooses it. Escape, a press outside or a choice closes
//! it, and focus goes back to the field unless `return_focus` says not to.
//!
//! The web's select is modal: it hides the rest of the page from assistive technology while it is open. GPUI has no
//! way to hide a part's nodes, so only the field hides itself while its list is open and the rest of the window is
//! still read; the list says it is modal to the suite's record, which reads the tree as the web's page is hidden.

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, ElementId, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement, Pixels,
    Point, RenderOnce, Role, ScrollbarSize, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Subscription, Task, Window, canvas, div, prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use crate::primitives::handlers::{Asks, On};
use crate::primitives::kept_row::KeptRow;
use crate::primitives::reveal::{Reveal, Revealed};
use crate::primitives::tabbing::Tabbing as _;
use crate::slot::SlotHandler;
use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{Pointer, focus_handle, own_ids, shadows},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    motion::Pop,
    observe::Observe,
    primitives::{
        Field, Popover, control_name,
        menu::next_match,
        overlay::{
            Align, Anchored, Change, Changer, EscapeKey, Kept, OnOpenChange, OpenWith, Opening,
            Placement, Placing, Trigger, WithOverlay, after_frame, follow, give_focus_back,
        },
        provided,
    },
    text::Typed,
    theme::colour,
};

static STYLES: Module = Module::new("primitives/Select/Select.module.css");

/// How long letters typed are added up.
const TYPEAHEAD: Duration = Duration::from_secs(1);
/// How far the pointer must move after the press that opened it before its release chooses.
const DRAG: f32 = 10.;

/// One option.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SelectOption {
    pub value: SharedString,
    pub label: SharedString,
    pub disabled: bool,
}

/// How the field looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SelectVariant {
    /// Text until hovered, for a value in a row.
    #[default]
    Quiet,
    /// A field, for a choice inside a card.
    Filled,
}

/// What a story's JSON gives a select, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SelectProps {
    /// What is being chosen; the field's accessible name. Left out inside a FormRow, which names it.
    pub label: Option<SharedString>,
    pub options: Vec<SelectOption>,
    /// The value chosen, or none yet, which shows the placeholder.
    pub value: Option<SharedString>,
    /// Shown while nothing is chosen.
    pub placeholder: Option<SharedString>,
    pub disabled: bool,
    pub variant: SelectVariant,
    /// The field's width; it does not grow with the value.
    pub width: Option<f32>,
    pub open: Option<bool>,
    pub default_open: bool,
    pub searchable: bool,
}

type OnChange = On<SharedString>;

/// One value from a list.
#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    props: SelectProps,
    on_change: Option<OnChange>,
    on_open_change: Option<OnOpenChange>,
    return_focus: Option<Asks>,
    style: StyleRefinement,
}

impl Select {
    pub fn new(
        id: impl Into<ElementId>,
        options: Vec<SelectOption>,
        value: Option<SharedString>,
    ) -> Select {
        Select {
            id: id.into(),
            props: SelectProps {
                options,
                value,
                ..SelectProps::default()
            },
            on_change: None,
            on_open_change: None,
            return_focus: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: SelectProps) -> Select {
        self.props = props;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Select {
        self.props.label = Some(label.into());
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Select {
        self.props.placeholder = Some(placeholder.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Select {
        self.props.disabled = disabled;
        self
    }

    pub fn variant(mut self, variant: SelectVariant) -> Select {
        self.props.variant = variant;
        self
    }

    /// A field over the options finds one: for a long list.
    pub fn searchable(mut self, searchable: bool) -> Select {
        self.props.searchable = searchable;
        self
    }

    pub fn width(mut self, width: f32) -> Select {
        self.props.width = Some(width);
        self
    }

    pub fn open(mut self, open: bool) -> Select {
        self.props.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> Select {
        self.props.default_open = open;
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Select {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Select {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Whether closing gives focus back to the field: not where choosing takes it on, such as back to a field being
    /// typed in.
    pub fn return_focus(mut self, on: impl Fn(&App) -> bool + 'static) -> Select {
        self.return_focus = Some(Rc::new(on));
        self
    }
}

impl Styled for Select {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a select keeps beside what every overlay does.
#[derive(Default)]
struct SelectKept {
    /// Letters typed in the last second, and the task that forgets them.
    search: String,
    forget: Option<Task<()>>,
    /// Where the press that opened it went down, until its release.
    press: Option<Point<Pixels>>,
    /// A press on the field while the list was open closed it; the field's own press is the same press.
    swallow: bool,
    /// It shut, and focus is to go back to the field once its list has gone: what was focused as it shut.
    giving_back: Option<Option<FocusHandle>>,
    /// The list's scroll, which keeps the option a key moved to in sight.
    reveal: Reveal,
    /// Hears the window lose the front, while its list is open.
    leaves: Option<Subscription>,
}

/// What the field and every option need.
#[derive(Clone)]
struct Choosing {
    options: Rc<Vec<SelectOption>>,
    focuses: Rc<Vec<FocusHandle>>,
    value: Option<SharedString>,
    on_change: Option<OnChange>,
    changer: Changer,
    kept: gpui_kit::Entity<SelectKept>,
    reveal: Reveal,
}

impl Choosing {
    fn enabled(&self) -> Vec<usize> {
        (0..self.options.len())
            .filter(|index| !self.options[*index].disabled)
            .collect()
    }

    /// The option chosen, or the first that can be.
    fn first(&self) -> Option<usize> {
        let chosen = self
            .value
            .as_ref()
            .and_then(|value| {
                self.options
                    .iter()
                    .position(|option| option.value == *value)
            })
            .filter(|index| !self.options[*index].disabled);
        chosen.or(self.enabled().first().copied())
    }

    fn choose(&self, index: usize, window: &mut Window, cx: &mut App) {
        let option = &self.options[index];
        if option.disabled {
            return;
        }
        // Told only of a change, as Radix's controllable state tells it.
        if let Some(on) = self
            .on_change
            .as_ref()
            .filter(|_| self.value.as_ref() != Some(&option.value))
        {
            on(option.value.clone(), window, cx);
        }
        self.changer.change(false, window, cx);
    }

    /// Radix's typeahead: the letters typed in the last second, and the next option that starts with them.
    fn type_ahead(
        &self,
        typed: &str,
        current: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        let search = format!("{}{typed}", self.kept.read(cx).search);
        let enabled = self.enabled();
        let texts: Vec<SharedString> = enabled
            .iter()
            .map(|index| self.options[*index].label.clone())
            .collect();
        let at = current.and_then(|current| enabled.iter().position(|index| *index == current));
        let next = next_match(&texts, &search, at).map(|at| enabled[at]);
        let kept = self.kept.clone();
        let forget = window.spawn(cx, async move |cx| {
            cx.background_executor().timer(TYPEAHEAD).await;
            cx.update(|_, cx| kept.update(cx, |kept, _| kept.search.clear()))
                .ok();
        });
        self.kept.update(cx, |kept, _| {
            kept.search = search;
            kept.forget = Some(forget);
        });
        next
    }

    fn typing_ahead(&self, cx: &App) -> bool {
        !self.kept.read(cx).search.is_empty()
    }
}

impl RenderOnce for Select {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.props.disabled |= crate::control::fieldset_disabled(cx);
        if self.props.searchable {
            return searchable(self, window, cx);
        }
        let id = self.id.clone();
        let props = self.props;
        let theme = super::retheme::page(cx);
        let kept = Kept::of(&id, props.default_open, window, cx);
        let select_kept =
            window.use_keyed_state((id.clone(), "select"), cx, |_, _| SelectKept::default());
        let changer = Changer::new(&kept, props.open, self.on_open_change.clone());
        let shown = changer.shown(cx) && !props.disabled;
        let trigger_focus = focus_handle(&(id.clone(), "trigger").into(), window, cx);
        let content_focus = focus_handle(&(id.clone(), "content").into(), window, cx);
        let ids = own_ids(
            &id,
            "option",
            props.options.iter().map(|option| &option.value),
        );
        let focuses: Vec<FocusHandle> = (ids.iter())
            .map(|id| focus_handle(id, window, cx))
            .collect();
        let choosing = Choosing {
            options: Rc::new(props.options.clone()),
            focuses: Rc::new(focuses),
            value: props.value.clone(),
            on_change: self.on_change.clone(),
            changer: changer.clone(),
            kept: select_kept.clone(),
            reveal: select_kept.read(cx).reveal.clone(),
        };

        let on_escape = {
            let changer = changer.clone();
            Rc::new(
                move |key: &mut EscapeKey, window: &mut Window, cx: &mut App| {
                    if !key.default_prevented() {
                        changer.change(false, window, cx);
                    }
                    true
                },
            )
        };
        match follow(&kept, shown, on_escape, window, cx) {
            Change::Opened => {
                let leaves = super::overlay::leaves(&select_kept, &changer, window, cx);
                select_kept.update(cx, |kept, _| kept.leaves = Some(leaves));
                // It opens on the value chosen.
                let (choosing, content) = (choosing.clone(), content_focus.clone());
                after_frame(window, cx, move |window, cx| match choosing.first() {
                    Some(first) => {
                        choosing.focuses[first].focus(window, cx);
                        choosing.reveal.ask();
                    }
                    None => content.focus(window, cx),
                });
            }
            Change::Shut => {
                select_kept.update(cx, |kept, _| {
                    kept.press = None;
                    kept.leaves = None;
                });
                super::overlay::drop_focus(&content_focus, window, cx);
                super::overlay::gives_back(&trigger_focus, window);
                let was = window.focused(cx);
                select_kept.update(cx, |kept, _| kept.giving_back = Some(was));
            }
            Change::Same => {}
        }
        let layer = kept.read(cx).layer.clone();
        if let Some(layer) = &layer {
            let (changer, anchor, select_kept) = (
                changer.clone(),
                kept.read(cx).anchor.clone(),
                select_kept.clone(),
            );
            layer.on_outside(Rc::new(move |event: &MouseDownEvent, window, cx| {
                let at = event.position;
                // A press on the field closes it, as any press outside does, and does nothing more: the field hears only
                // the first button's.
                if event.button == MouseButton::Left
                    && anchor.get().is_some_and(|anchor| anchor.contains(&at))
                {
                    select_kept.update(cx, |kept, _| kept.swallow = true);
                }
                changer.change(false, window, cx);
            }));
        }

        let (anchor, placed, hovered, pressed) = {
            let kept = kept.read(cx);
            (
                kept.anchor.clone(),
                kept.placed.clone(),
                kept.hovered.clone(),
                kept.pressed.clone(),
            )
        };
        let field = field(&id, &props, shown, &trigger_focus, &self.style, window, cx);
        let disabled = props.disabled;
        let trigger = Trigger::new(field, anchor.clone())
            .kept(hovered, pressed)
            .when(!disabled, |trigger| {
                let (press, keys) = (choosing.clone(), choosing.clone());
                trigger
                    .on_press(move |event: &MouseDownEvent, window, cx| {
                        if press.kept.read(cx).swallow {
                            press.kept.update(cx, |kept, _| kept.swallow = false);
                            return;
                        }
                        if event.button != MouseButton::Left
                            || event.modifiers.control
                            || press.changer.shown(cx)
                        {
                            return;
                        }
                        press
                            .kept
                            .update(cx, |kept, _| kept.press = Some(event.position));
                        press.changer.change(true, window, cx);
                        window.prevent_default();
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if keys.changer.shown(cx) {
                            return;
                        }
                        let modified =
                            key.modifiers.control || key.modifiers.alt || key.modifiers.platform;
                        let typing = keys.typing_ahead(cx);
                        if !modified
                            && let Some(typed) = key
                                .key_char
                                .as_ref()
                                .filter(|typed| typed.chars().count() == 1)
                            && !(typed == " " && typing)
                        {
                            // Letters typed on the closed field choose at once.
                            let current = keys.value.as_ref().and_then(|value| {
                                keys.options
                                    .iter()
                                    .position(|option| option.value == *value)
                            });
                            if key.key != "space"
                                && let Some(next) = keys.type_ahead(typed, current, window, cx)
                                && let Some(on) = &keys.on_change
                            {
                                on(keys.options[next].value.clone(), window, cx);
                            }
                        }
                        if typing && key.key == "space" {
                            return;
                        }
                        if matches!(key.key.as_str(), "space" | "enter" | "up" | "down")
                            && !modified
                        {
                            keys.changer.change(true, window, cx);
                            window.prevent_default();
                        }
                    })
            });

        let pop = Pop::sample((id.clone(), "pop"), shown, window, cx);
        let pop = if shown { pop } else { pop.heard() };
        // Gone, focus goes back to the field, as a menu's to its button, unless it was put somewhere since.
        if (shown || !pop.shown)
            && let Some(was) = select_kept.update(cx, |kept, _| kept.giving_back.take())
        {
            let last = super::overlay::has_gone(&trigger_focus, window);
            let now = window.focused(cx);
            let since = now.is_some() && now != was;
            if !shown && last && !since && self.return_focus.as_ref().is_none_or(|back| back(cx)) {
                let trigger = trigger_focus.clone();
                after_frame(window, cx, move |window, cx| {
                    give_focus_back(&trigger, window, cx);
                });
            }
        }
        let content = pop.shown.then(|| {
            let anchored = anchor.get();
            let available = placed.get().map(|placed| placed.available);
            let content_bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
            let options: Vec<AnyElement> = props
                .options
                .iter()
                .enumerate()
                .map(|(index, option)| {
                    Item {
                        id: ids[index].clone(),
                        index,
                        checked: props.value.as_ref() == Some(&option.value),
                        option: option.clone(),
                        choosing: choosing.clone(),
                        content: content_focus.clone(),
                        live: shown,
                    }
                    .make(window, cx)
                })
                .collect();
            let keys = choosing.clone();
            let release = (choosing.clone(), content_bounds.clone());
            let content = div()
                .id((id.clone(), "content"))
                .role(Role::ListBox)
                .track_focus(&content_focus)
                .track_scroll(choosing.reveal.scroll())
                .root_type(cx.theme())
                .relative()
                .flex()
                .flex_col()
                .when_some(anchored, |content, anchored| {
                    content.min_w(anchored.size.width)
                })
                .when_some(available, |content, available| {
                    content.max_h(available.height)
                })
                .overflow_y_scroll()
                // Radix's viewport hides its scrollbar (`scrollbar-width: none`).
                .map(|mut content| {
                    content.style().scrollbar_size = Some(ScrollbarSize::None);
                    content
                })
                .p(px(4.))
                .bg(colour(theme.paper))
                .border_1()
                .border_color(colour(theme.line_2))
                .rounded(px(tokens::R_LG))
                .shadow(shadows(theme.lift_pop))
                .opacity(pop.opacity)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    content_key(&keys, event, window, cx)
                })
                // Tab stays in the list, as Radix's select content prevents it.
                .on_tab(|_, _, _| {}, cx)
                .child(
                    // Where the list is, and the release of the press that opened it.
                    canvas(
                        move |bounds, _, _| bounds,
                        move |_, bounds, window, _| {
                            let (choosing, content_bounds) = release.clone();
                            content_bounds.set(Some(bounds));
                            window.on_mouse_event(
                                move |event: &MouseUpEvent, phase, window, cx| {
                                    if phase != DispatchPhase::Capture {
                                        return;
                                    }
                                    let Some(at) =
                                        choosing.kept.update(cx, |kept, _| kept.press.take())
                                    else {
                                        return;
                                    };
                                    let moved = (event.position.x - at.x)
                                        .abs()
                                        .max((event.position.y - at.y).abs());
                                    let near = moved <= px(DRAG);
                                    // Too near where it went down, the release chooses nothing (Radix prevents it).
                                    if near {
                                        window.prevent_default();
                                    }
                                    let inside = content_bounds
                                        .get()
                                        .is_some_and(|bounds| bounds.contains(&event.position));
                                    if !near && !inside {
                                        choosing.changer.change(false, window, cx);
                                    }
                                },
                            );
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .children(options);
            Anchored::new(
                anchor,
                Placing::new(Placement::Below, Align::Start).offset(4.),
                {
                    // `.content`, as the web's motion capture names it once it has gone.
                    // It is modal, as Radix's is: the layers under it are not in the tree the suite reads.
                    crate::observe::say(crate::observe::Said {
                        part: Some("content"),
                        modal: true,
                        ..Default::default()
                    });
                    let covers = crate::aria::Aria {
                        covers: shown,
                        ..Default::default()
                    };
                    crate::aria::AriaExt::aria(content, covers).observe()
                },
            )
            .scale(pop.scale)
            .placed(placed)
            .layer(layer)
            .inert(!shown)
            .into_any_element()
        });
        WithOverlay::new(id.clone(), trigger, content, tokens::Z_TIP).into_any_element()
    }
}

/// What a searchable list keeps: whether it is open, what is typed, and which option the keys are on.
#[derive(Default)]
struct Search {
    open: Option<bool>,
    query: String,
    /// How many times it was opened: each time its field is given nothing typed, where it is there still from the last.
    openings: usize,
    row: KeptRow<SharedString>,
    /// The list's scroll, which keeps the option the keys are on in sight.
    reveal: Reveal,
}

/// A long list behind a field that finds in it: a popover holding a field over a listbox. Typing narrows the list, the
/// arrows move in what is left, and Return chooses; a press chooses, and focus stays in the field, which owns the
/// keys.
///
/// The web's field is a `combobox` whose `aria-activedescendant` names the option the keys are on; the kit's field is
/// a text field GPUI can't give another role or an active descendant, so the option says it is selected only by
/// `aria-selected`, as the web's does too.
fn searchable(select: Select, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = select.id.clone();
    let props = select.props;
    let theme = super::retheme::page(cx);
    let text = &althar_words::words().kit.primitives.select;
    let (name, description) = control_name(props.label.clone());
    let search = window.use_keyed_state((id.clone(), "search"), cx, |_, _| Search {
        open: Some(props.default_open),
        ..Search::default()
    });
    let open = props.open.or(search.read(cx).open).unwrap_or(false) && !props.disabled;
    let query = search.read(cx).query.trim().to_lowercase();
    let options = Rc::new(props.options.clone());
    let found: Rc<Vec<usize>> = Rc::new(
        (0..options.len())
            .filter(|index| options[*index].label.to_lowercase().contains(&query))
            .collect(),
    );
    let chosen = props
        .value
        .as_ref()
        .and_then(|value| options.iter().position(|option| option.value == *value));
    let at = search.update(cx, |search, _| {
        (search.row).among(found.iter().map(|index| &options[*index].value))
    });
    let reveal = search.read(cx).reveal.clone();

    let on_change = select.on_change.clone();
    let set_open: On<bool> = {
        let (search, on_open_change) = (search.clone(), select.on_open_change.clone());
        let values: Vec<SharedString> = options.iter().map(|one| one.value.clone()).collect();
        Rc::new(move |next, window, cx| {
            search.update(cx, |search, _| {
                search.open = Some(next);
                // It opens on the value chosen, with nothing typed.
                if next {
                    search.query.clear();
                    search.openings += 1;
                    let on = chosen.and_then(|at| values.get(at).cloned());
                    search.row.move_to(chosen.unwrap_or(0), on);
                    search.reveal.ask();
                }
            });
            if let Some(on) = &on_open_change {
                on(next, window, cx);
            }
            window.refresh();
        })
    };
    let choose: On<usize> = {
        let (options, set_open) = (options.clone(), set_open.clone());
        Rc::new(move |index, window, cx| {
            let option = &options[index];
            if option.disabled {
                return;
            }
            // Told only of a change, as Radix's controllable state tells it.
            if let Some(on) = on_change.as_ref().filter(|_| chosen != Some(index)) {
                on(option.value.clone(), window, cx);
            }
            set_open(false, window, cx);
        })
    };

    // The field that opens it: the value chosen, or the placeholder, quieter.
    let shown = chosen
        .map(|index| (options[index].label.clone(), false))
        .or(props
            .placeholder
            .clone()
            .map(|placeholder| (placeholder, true)));
    let trigger_id: ElementId = (id.clone(), "trigger").into();
    let style = select.style.clone();
    let field_props = props.clone();
    let trigger = OpenWith(Box::new(move |opening: Opening| {
        let element = SearchTrigger {
            id: trigger_id,
            props: field_props,
            name,
            description,
            shown,
            opening,
            style,
        }
        .into_any_element();
        (element, true)
    }));

    let field = {
        let (keys, found, choose) = (search.clone(), found.clone(), choose.clone());
        let values = options.clone();
        let search = search.clone();
        div()
            .pt(px(6.))
            .px(px(6.))
            .pb(px(4.))
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.modifiers.modified() {
                    return;
                }
                let at = keys.read(cx).row.at().min(found.len().saturating_sub(1));
                match key.key.as_str() {
                    "down" | "up" => {
                        let to = match key.key.as_str() {
                            "down" => (at + 1).min(found.len().saturating_sub(1)),
                            _ => at.saturating_sub(1),
                        };
                        let on = found.get(to).map(|index| values[*index].value.clone());
                        keys.update(cx, |search, _| {
                            search.row.move_to(to, on);
                            search.reveal.ask();
                        });
                    }
                    "enter" => {
                        if let Some(index) = found.get(at) {
                            choose(*index, window, cx);
                        }
                    }
                    _ => return,
                }
                window.prevent_default();
                cx.stop_propagation();
                window.refresh();
            })
            .child(
                Field::new((id.clone(), "find"))
                    .combobox()
                    .placeholder(text.search)
                    .aria_label(text.search)
                    .given_again_on(search.read(cx).openings.to_string())
                    .w_full()
                    .on_change({
                        let search = search.clone();
                        move |query, window, cx| {
                            search.update(cx, |search, _| {
                                search.query = query.to_string();
                                search.row.first();
                            });
                            window.refresh();
                        }
                    }),
            )
    };
    let ids = own_ids(&id, "found", options.iter().map(|option| &option.value));
    let items: Vec<AnyElement> = found
        .iter()
        .enumerate()
        .map(|(place, index)| {
            let option = &options[*index];
            let checked = chosen == Some(*index);
            let (hover, press) = (search.clone(), choose.clone());
            let (index, pointed) = (*index, option.value.clone());
            let item = div()
                .id(ids[index].clone())
                .role(Role::ListBoxOption)
                .aria_label(option.label.clone())
                .aria_selected(checked)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(28.))
                .px(px(8.))
                .rounded(px(5.))
                .text_size(px(12.5))
                .text_color(colour(if option.disabled {
                    theme.t_4
                } else {
                    theme.t_1
                }))
                .when(!option.disabled, |item| item.cursor_pointer())
                .when(checked, |item| item.font_weight(gpui_kit::FontWeight(550.)))
                .when(place == at, |item| item.bg(colour(theme.hover_paper)))
                // Heard only of the pointer's own moves: a row the keys bring under a resting one doesn't take their place.
                .on_mouse_move(move |_, window, cx| {
                    if hover.read(cx).row.at() != place {
                        let on = Some(pointed.clone());
                        hover.update(cx, |search, _| search.row.move_to(place, on));
                        window.refresh();
                    }
                })
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| press(index, window, cx))
                .child(option.label.clone())
                .when(checked, |item| {
                    item.child(
                        div()
                            .flex()
                            .ml_auto()
                            .child(Icon::new(IconName::Check).size(11.)),
                    )
                })
                .aria(Aria {
                    disabled: option.disabled,
                    active: place == at,
                    ..Aria::default()
                })
                .observe();
            Revealed::new(item, place == at, &reveal).into_any_element()
        })
        .collect();
    let list = div()
        .id((id.clone(), "options"))
        .track_scroll(reveal.scroll())
        .role(Role::ListBox)
        .aria_label(props.label.clone().unwrap_or(text.search.into()))
        .flex()
        .flex_col()
        .max_h(px(280.))
        .px(px(4.))
        .pb(px(4.))
        .overflow_y_scroll()
        .when(found.is_empty(), |list| {
            list.child(
                div()
                    .py(px(6.))
                    .px(px(8.))
                    .text_size(px(12.5))
                    .text_color(colour(theme.t_3))
                    .child(text.none),
            )
        })
        .children(items)
        .observe();
    let set = set_open.clone();
    Popover::new(
        id.clone(),
        trigger,
        props.label.clone().unwrap_or(text.search.into()),
    )
    .padded(false)
    .open(open)
    .on_open_change(move |next, window, cx| set(next, window, cx))
    .min_w(px(props.width.unwrap_or(0.).max(220.)))
    .child(field)
    .child(list)
    .into_any_element()
}

/// The button that opens a searchable list.
#[derive(IntoElement)]
struct SearchTrigger {
    id: ElementId,
    props: SelectProps,
    name: Option<SharedString>,
    description: Option<SharedString>,
    /// What it shows, and whether that is the placeholder.
    shown: Option<(SharedString, bool)>,
    opening: Opening,
    style: StyleRefinement,
}

impl RenderOnce for SearchTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.opening.expanded == Some(true);
        let focus = self.opening.focus.clone();
        let forced = forced::take(Kind::new("button"));
        let pointer = Pointer::read(&self.id, &focus, forced, window, cx);
        let disabled = self.props.disabled;
        let host = div()
            .id(self.id.clone())
            .role(Role::Button)
            .when_some(self.name, |button, name| button.aria_label(name))
            .when_some(self.description, |button, description| {
                button.aria_description(description)
            })
            .aria_expanded(open)
            .when(!disabled, |button| {
                button
                    .track_focus(&focus.clone().tab_stop(true))
                    .cursor_pointer()
            });
        let host = Pointer::track(&self.id, host, window, cx);
        let (shown, placeholder) = match self.shown {
            Some((shown, placeholder)) => (Some(shown), placeholder),
            None => (None, true),
        };
        let has_popup = self.opening.popup;
        trigger_el(&self.props, open)
            .id(self.id.clone())
            .pointer(pointer)
            .disabled(disabled)
            .on(host)
            .finish(move |button| {
                button
                    .aria(Aria {
                        disabled,
                        has_popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .refine(&self.style)
            .child(
                El::new()
                    .tag("span")
                    .when(placeholder, |span| span.class(&STYLES, "placeholder"))
                    .when_some(shown, |span, shown| span.text(shown)),
            )
            .child(chev())
    }
}

/// Given to the control a settings row holds: a select there is never wider than what it stands in
/// (`.rowControl > [style*='width']`), which a row can't say of an element made already. `false` for one that is in
/// something else there, which keeps its width.
pub struct GivesWidthUp(pub bool);

/// `.trigger` with its variant: what both fields are, before what they hold.
fn trigger_el(props: &SelectProps, open: bool) -> El {
    el(&STYLES, "trigger")
        .tag("button")
        .class(
            &STYLES,
            match props.variant {
                SelectVariant::Quiet => "quiet",
                SelectVariant::Filled => "filled",
            },
        )
        .attr("data-state", if open { "open" } else { "closed" })
        .when_some(props.width, |el, width| {
            el.style("width", format!("{width}px")).when(
                provided::<GivesWidthUp>().is_some_and(|gives| gives.0),
                |el| el.style("max-width", "100%"),
            )
        })
}

/// `.chev`: the chevron after the value.
fn chev() -> El {
    el(&STYLES, "chev")
        .tag("span")
        .glyph(Icon::new(IconName::ChevronD).size(9.))
}

/// What Select's `.trigger` and its `.quiet` or `.filled` look are, for a field of that `variant` (BranchSelect's
/// composes them).
pub(super) fn field_look(
    variant: SelectVariant,
    disabled: bool,
    hovered: bool,
    held: bool,
    open: bool,
    cx: &App,
) -> (tokens::Rgba, tokens::Rgba, tokens::Rgba) {
    let theme = cx.theme().tokens;
    let quiet = variant == SelectVariant::Quiet;
    let lit = (hovered && !disabled) || open;
    let none = tokens::Rgba::TRANSPARENT;
    // `:hover` and `[data-state='open']` light it; `:active` sets the background alone.
    let background = match (held && !disabled, quiet, lit) {
        (true, _, _) => theme.pressed_paper,
        (false, true, true) => theme.paper,
        (false, true, false) => none,
        (false, false, true) => theme.parts.field_hover.unwrap_or(theme.n_3),
        (false, false, false) => theme.tile,
    };
    let edge_ink = if quiet && !lit { none } else { theme.line_2 };
    let ink = match (disabled, quiet, lit) {
        (true, _, _) => theme.t_4,
        (false, true, false) => theme.t_2,
        _ => theme.t_1,
    };
    (background, edge_ink, ink)
}

/// The field: the value, or the placeholder, and a chevron.
fn field(
    id: &ElementId,
    props: &SelectProps,
    open: bool,
    focus: &FocusHandle,
    style: &StyleRefinement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (name, description) = control_name(props.label.clone());
    let field_id: ElementId = (id.clone(), "trigger").into();
    let forced = forced::take(Kind::new("button").role("combobox"));
    let pointer = Pointer::read(&field_id, focus, forced, window, cx);
    let disabled = props.disabled;
    let chosen = props
        .value
        .as_ref()
        .and_then(|value| props.options.iter().find(|option| option.value == *value));
    let shown: Option<SharedString> = chosen
        .map(|option| option.label.clone())
        .or(props.placeholder.clone());
    let host = div()
        .id(field_id.clone())
        // Open, its list is modal: the field is hidden from assistive technology, as the rest of the page is.
        .map(|field| {
            field
                .role(Role::ComboBox)
                .aria_expanded(open)
                .when_some(name.clone(), |field, name| field.aria_label(name))
                .when_some(description.clone(), |field, description| {
                    field.aria_description(description)
                })
                .when_some(chosen.map(|option| option.label.clone()), |field, value| {
                    field.aria_value(value)
                })
        })
        .when(!disabled, |field| {
            field
                .track_focus(&focus.clone().tab_stop(true))
                .cursor_pointer()
        });
    let host = Pointer::track(&field_id, host, window, cx);
    trigger_el(props, open)
        .id(field_id.clone())
        .pointer(pointer)
        .disabled(disabled)
        // Radix's `data-disabled`, which the module's `:not([data-disabled])` reads.
        .when(disabled, |el| el.attr("data-disabled", ""))
        .on(host)
        .finish(move |field| {
            field
                .aria(Aria {
                    disabled,
                    has_popup: (!open).then_some(crate::aria::HasPopup::Listbox),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
        })
        .refine(style)
        .child(
            El::new()
                .tag("span")
                .when_some(shown, |span, shown| span.text(shown)),
        )
        .child(chev())
        .into_any_element()
}

/// The list's keys: Tab stays; letters find; the arrows, Home and End move, without going round.
fn content_key(choosing: &Choosing, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    let modified = key.modifiers.control || key.modifiers.alt || key.modifiers.platform;
    let current = choosing
        .focuses
        .iter()
        .position(|focus| focus.is_focused(window));
    if !modified
        && let Some(typed) = key
            .key_char
            .as_ref()
            .filter(|typed| typed.chars().count() == 1)
        // Space chooses, but while letters are being typed it is one of them, as in Radix's typeahead.
        && (key.key != "space" || choosing.typing_ahead(cx))
    {
        if let Some(next) = choosing.type_ahead(typed, current, window, cx) {
            choosing.focuses[next].focus(window, cx);
            choosing.reveal.ask();
        }
        cx.stop_propagation();
        return;
    }
    if modified {
        return;
    }
    let enabled = choosing.enabled();
    if enabled.is_empty() {
        return;
    }
    let at = current.and_then(|current| enabled.iter().position(|index| *index == current));
    let next = match (at, key.key.as_str()) {
        (_, "home") => Some(0),
        (_, "end") => Some(enabled.len() - 1),
        (None, "down") => Some(0),
        (None, "up") => Some(enabled.len() - 1),
        (Some(at), "down") => Some((at + 1).min(enabled.len() - 1)),
        (Some(at), "up") => Some(at.saturating_sub(1)),
        _ => None,
    };
    if let Some(next) = next {
        choosing.focuses[enabled[next]].focus(window, cx);
        choosing.reveal.ask();
        window.prevent_default();
        cx.stop_propagation();
    }
}

/// One option as it is drawn.
struct Item {
    id: ElementId,
    index: usize,
    checked: bool,
    option: SelectOption,
    choosing: Choosing,
    content: FocusHandle,
    live: bool,
}

impl Item {
    fn make(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let Item {
            id,
            index,
            checked,
            option,
            choosing,
            content,
            live,
        } = self;
        let theme = super::retheme::page(cx);
        let focus = choosing.focuses[index].clone();
        let reveal = choosing.reveal.clone();
        let disabled = option.disabled;
        let pointer = Pointer::read(&id, &focus, forced::Forced::default(), window, cx);
        let highlighted = focus.is_focused(window);
        let background = match (disabled, pointer.held, highlighted) {
            (false, true, _) => theme.pressed_paper,
            (_, _, true) => theme.hover_paper,
            _ => tokens::Rgba::TRANSPARENT,
        };
        let (moved, up, keys) = (choosing.clone(), choosing.clone(), choosing.clone());
        let item = div()
            .id(id.clone())
            .role(Role::ListBoxOption)
            .aria_label(option.label.clone())
            // Radix's: the option chosen says so while it is the one highlighted.
            .aria_selected(checked && highlighted)
            .track_focus(&focus.clone().tab_stop(false))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(28.))
            .px(px(8.))
            .rounded(px(5.))
            .text_size(px(12.5))
            .text_color(colour(if disabled { theme.t_4 } else { theme.t_1 }))
            .when(checked, |item| item.font_weight(gpui_kit::FontWeight(550.)))
            .bg(colour(background))
            .child(option.label.clone())
            .when(checked, |item| {
                item.child(
                    div()
                        .flex()
                        .ml_auto()
                        .child(Icon::new(IconName::Check).size(11.)),
                )
            })
            .when(live, |item| {
                let leave = content.clone();
                item.on_mouse_move(move |_, window, cx| {
                    // The pointer highlights what it is over; a disabled option gives focus to the list.
                    let target = if disabled {
                        leave.clone()
                    } else {
                        moved.focuses[index].clone()
                    };
                    if !target.is_focused(window) {
                        target.focus(window, cx);
                    }
                })
                .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                    if !window.default_prevented() {
                        up.choose(index, window, cx);
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.modified() {
                        return;
                    }
                    if key.key == "enter" || (key.key == "space" && !keys.typing_ahead(cx)) {
                        keys.choose(index, window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                })
            });
        // The pointer gone from it, the list has the keys again.
        let left = live.then(|| {
            Rc::new(move |hovered: &bool, window: &mut Window, cx: &mut App| {
                if !*hovered && focus.is_focused(window) {
                    content.focus(window, cx);
                }
            }) as SlotHandler<bool>
        });
        let item = Pointer::track_hearing(&id, item, left, window, cx)
            .aria(Aria {
                disabled,
                ..Aria::default()
            })
            .observe();
        Revealed::new(item, highlighted, &reveal).into_any_element()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::time::Duration;

    use gpui_kit::{
        IntoElement, ParentElement, SharedString, Styled, VisualTestContext, accesskit, div, px,
    };

    use super::{Select, SelectOption, SelectVariant};
    use crate::harness::{Count, after, app, click, keys, nodes, open};

    fn options(count: usize) -> Vec<SelectOption> {
        (1..=count)
            .map(|at| SelectOption {
                value: SharedString::from(format!("{at}")),
                label: SharedString::from(format!("Choice {at}")),
                disabled: false,
            })
            .collect()
    }

    fn named(
        role: accesskit::Role,
        name: &str,
        cx: &mut VisualTestContext,
    ) -> crate::observe::Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a {role:?} named {name}"))
    }

    /// One given a width keeps it in a row that is as wide as what is in it, and gives it up in one that is shorter.
    #[test]
    fn a_width_is_kept_where_there_is_room_and_given_up_where_there_is_not() {
        for variant in [SelectVariant::Quiet, SelectVariant::Filled] {
            for (room, most) in [(600., 190.), (100., 107.)] {
                let app = Box::leak(Box::new(app()));
                let cx = open(app, move |_, _| {
                    let select = Select::new("choice", options(5), Some("1".into()))
                        .label("Choice")
                        .variant(variant)
                        .width(190.);
                    div()
                        .w(px(room))
                        .flex()
                        .child(div().flex().min_w(px(0.)).child(select))
                        .into_any_element()
                });
                let field = named(accesskit::Role::ComboBox, "Choice", cx).bounds;
                let wide = f32::from(field.size.width);
                match room > 190. {
                    true => assert_eq!(wide, most),
                    false => assert!(wide <= most, "{wide}"),
                }
            }
        }
    }

    /// A press opens it; a press on another option chooses it; a press on the one chosen closes it unchanged.
    #[test]
    fn a_press_chooses_and_only_a_change_is_told() {
        let chosen = Count::default();
        let app = Box::leak(Box::new(app()));
        let told = chosen.clone();
        let cx = open(app, move |_, _| {
            let told = told.clone();
            Select::new("choice", options(5), Some("1".into()))
                .label("Choice")
                .on_change(move |_, _, _| told.bump())
                .into_any_element()
        });
        let field = named(accesskit::Role::ComboBox, "Choice", cx).bounds;
        click(field.center(), cx);
        after(Duration::from_secs(1), cx);
        let first = named(accesskit::Role::ListBoxOption, "Choice 1", cx).bounds;
        click(first.center(), cx);
        after(Duration::from_secs(1), cx);
        assert_eq!(chosen.get(), 0);
        assert!(
            nodes(cx)
                .iter()
                .all(|node| node.node.role() != accesskit::Role::ListBoxOption)
        );
        click(field.center(), cx);
        after(Duration::from_secs(1), cx);
        let third = named(accesskit::Role::ListBoxOption, "Choice 3", cx).bounds;
        click(third.center(), cx);
        after(Duration::from_secs(1), cx);
        assert_eq!(chosen.get(), 1);
    }

    /// Opened and chosen from by presses, it gives its field the focus back shown where a key was pressed before, as
    /// Chromium's does: the press that opens it moves no focus.
    #[test]
    fn a_choice_pressed_after_typing_shows_the_focus_it_gives_back() {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            // Kept from frame to frame, as in the app: it is drawn again only as something it asked changes.
            let select = crate::css::kept("kept", (), |_, _| {
                Select::new("choice", options(5), Some("1".into())).label("Choice")
            });
            div()
                .flex()
                .flex_col()
                .child(crate::primitives::Button::new("before", "Before"))
                .child(select)
                .into_any_element()
        });
        for typed in [false, true] {
            let before = named(accesskit::Role::Button, "Before", cx).bounds;
            click(before.center(), cx);
            if typed {
                keys("x", cx);
            }
            let field = named(accesskit::Role::ComboBox, "Choice", cx).bounds;
            click(field.center(), cx);
            after(Duration::from_secs(1), cx);
            // The pointer comes over it first, which gives it the focus.
            let third = named(accesskit::Role::ListBoxOption, "Choice 3", cx).bounds;
            cx.simulate_mouse_move(third.center(), None, gpui_kit::Modifiers::none());
            after(Duration::from_millis(100), cx);
            cx.simulate_click(third.center(), gpui_kit::Modifiers::none());
            // Only what asked for a frame draws one, as in the app, till it has gone and the field has the focus.
            for _ in 0..40 {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                });
            }
            assert_eq!(
                cx.update(|window, cx| window.stale_in_frame(cx)),
                None,
                "typed: {typed}"
            );
            after(Duration::from_millis(16), cx);
            assert!(cx.update(|window, cx| window.focused(cx)).is_some());
            let shows = cx.update(|window, _| crate::control::focus_shows(window));
            assert_eq!(shows, typed);
        }
    }

    /// Chosen from while the one before is still leaving, a select has the focus back in its own field: the last to shut
    /// gives it.
    #[test]
    fn two_chosen_from_at_once_leave_the_focus_in_the_last() {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            let select = |id: &'static str, label: &'static str| {
                Select::new(id, options(5), Some("1".into())).label(label)
            };
            div()
                .flex()
                .flex_col()
                .gap(px(200.))
                .child(select("first", "First"))
                .child(select("last", "Last"))
                .into_any_element()
        });
        let a_frame = Duration::from_millis(16);
        for label in ["First", "Last"] {
            let field = named(accesskit::Role::ComboBox, label, cx).bounds;
            click(field.center(), cx);
            for _ in 0..4 {
                after(a_frame, cx);
            }
            // Its own: the first's list is still there, leaving.
            let its = |node: &crate::observe::Node| {
                node.node.role() == accesskit::Role::ListBoxOption
                    && node.bounds.top() > field.top()
            };
            let option = nodes(cx).into_iter().rfind(its).expect("an option");
            click(option.bounds.center(), cx);
        }
        for _ in 0..20 {
            after(a_frame, cx);
        }
        // Enter opens the one with the focus.
        keys("enter", cx);
        after(a_frame, cx);
        let first = named(accesskit::Role::ComboBox, "First", cx).node;
        let last = named(accesskit::Role::ComboBox, "Last", cx).node;
        assert_eq!(
            (first.is_expanded(), last.is_expanded()),
            (Some(false), Some(true))
        );
    }

    /// A press of another button on its field shuts the open list, and the next press opens it: only the press that shuts
    /// it is spent on that.
    #[test]
    fn shut_by_another_button_on_its_field_the_next_press_opens_it() {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            Select::new("choice", options(5), Some("1".into()))
                .label("Choice")
                .into_any_element()
        });
        let field = named(accesskit::Role::ComboBox, "Choice", cx).bounds;
        let listed = |cx: &mut VisualTestContext| {
            after(Duration::from_secs(1), cx);
            (nodes(cx).iter()).any(|node| node.node.role() == accesskit::Role::ListBoxOption)
        };
        for button in [gpui_kit::MouseButton::Left, gpui_kit::MouseButton::Right] {
            click(field.center(), cx);
            assert!(listed(cx), "opened, before {button:?}");
            cx.simulate_mouse_down(field.center(), button, gpui_kit::Modifiers::none());
            cx.simulate_mouse_up(field.center(), button, gpui_kit::Modifiers::none());
            assert!(!listed(cx), "shut by {button:?}");
        }
        click(field.center(), cx);
        assert!(listed(cx), "opened after a press of another button shut it");
    }

    /// Searchable, opened again as it goes, it has nothing typed in it, as the web's controlled field hasn't: what is typed
    /// then is all it looks for.
    #[test]
    fn opened_again_as_it_goes_nothing_is_typed_in_it() {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            Select::new("choice", options(5), Some("1".into()))
                .label("Choice")
                .searchable(true)
                .into_any_element()
        });
        let listed = |cx: &mut VisualTestContext| {
            (nodes(cx).iter())
                .filter(|node| node.node.role() == accesskit::Role::ListBoxOption)
                .count()
        };
        let field = named(accesskit::Role::Button, "Choice", cx).bounds;
        click(field.center(), cx);
        after(Duration::from_secs(1), cx);
        crate::harness::typed("3", cx);
        after(Duration::from_millis(16), cx);
        assert_eq!(listed(cx), 1);
        keys("escape", cx);
        after(Duration::from_millis(16), cx);
        click(field.center(), cx);
        after(Duration::from_secs(1), cx);
        assert_eq!(listed(cx), 5);
        crate::harness::typed("4", cx);
        after(Duration::from_millis(16), cx);
        assert_eq!(listed(cx), 1, "it looks for 4 alone");
    }

    /// Tab stays in the open list, as Radix's select content prevents it, in the app's window too.
    #[test]
    fn tab_stays_in_the_list() {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            Select::new("choice", options(5), Some("2".into()))
                .label("Choice")
                .default_open(true)
                .into_any_element()
        });
        after(Duration::from_secs(1), cx);
        let focused = |cx: &mut VisualTestContext| cx.update(|window, cx| window.focused(cx));
        let before = focused(cx);
        assert!(before.is_some());
        keys("tab", cx);
        assert_eq!(focused(cx), before);
        assert!(
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == accesskit::Role::ListBoxOption)
        );
    }

    /// The arrows keep the option they move to in sight, as Radix scrolls it into view.
    #[test]
    fn the_arrows_scroll_to_the_option() {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            Select::new("choice", options(80), Some("1".into()))
                .label("Choice")
                .default_open(true)
                .into_any_element()
        });
        after(Duration::from_secs(1), cx);
        let list = nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == accesskit::Role::ListBox)
            .expect("the list")
            .bounds;
        keys("end", cx);
        after(Duration::ZERO, cx);
        let last = named(accesskit::Role::ListBoxOption, "Choice 80", cx).bounds;
        assert!(
            last.bottom() <= list.bottom() + gpui_kit::px(0.5),
            "{last:?} in {list:?}"
        );
        assert!(last.top() >= list.top(), "{last:?} in {list:?}");
        keys("home", cx);
        after(Duration::ZERO, cx);
        let first = named(accesskit::Role::ListBoxOption, "Choice 1", cx).bounds;
        assert!(first.top() >= list.top(), "{first:?} in {list:?}");
    }

    /// Tab goes to it, plain or searchable, as to any field.
    #[test]
    fn tab_goes_to_it() {
        for searched in [false, true] {
            let app = Box::leak(Box::new(app()));
            let cx = open(app, move |_, _| {
                let mut select =
                    Select::new("choice", options(5), Some("2".into())).label("Choice");
                select.props.searchable = searched;
                select.into_any_element()
            });
            assert!(cx.update(|window, cx| window.focused(cx)).is_none());
            cx.update(|window, cx| window.focus_next(cx));
            assert!(cx.update(|window, cx| window.focused(cx)).is_some());
        }
    }

    /// Moved to with the arrows, an option stays the one Enter chooses where the options change under it.
    #[test]
    fn a_list_found_in_stays_on_the_option_moved_to() {
        use std::{
            cell::{Cell, RefCell},
            rc::Rc,
        };

        let (more, told) = (Rc::new(Cell::new(false)), Rc::new(RefCell::new(Vec::new())));
        let (now, tells) = (more.clone(), told.clone());
        let app = Box::leak(Box::new(app()));
        let cx = open(app, move |_, _| {
            let tells = tells.clone();
            let mut all = options(3);
            if now.get() {
                let atlas = SelectOption {
                    value: "atlas".into(),
                    label: "Atlas".into(),
                    disabled: false,
                };
                all.insert(0, atlas);
            }
            Select::new("choice", all, Some("2".into()))
                .label("Choice")
                .searchable(true)
                .on_change(move |value, _, _| tells.borrow_mut().push(value))
                .into_any_element()
        });
        cx.update(|window, cx| window.focus_next(cx));
        keys("enter", cx);
        after(Duration::from_millis(400), cx);
        keys("down", cx);
        more.set(true);
        after(Duration::ZERO, cx);
        keys("enter", cx);
        assert_eq!(told.borrow().len(), 1);
        assert_eq!(told.borrow()[0].to_string(), "3");
    }
}
