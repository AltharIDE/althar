//! `composer/ModelBrowser`: every model every connected runtime offers, searchable, with pins, default efforts and a
//! switch to take a model off. A modal dialog laid out like a command palette with a filter rail: you arrive typing.
//! The arrows move from the search into the list and along it, Enter uses the first model that can be used, ⌘P pins
//! the one you are on, Escape closes it.
//!
//! What the web gets from Radix's `Dialog` is made here without the kit's `Dialog`, whose box is a titled question:
//! the dialog is drawn over the page as the kit's modals are (`defer_draw`, in its own observed layer), takes the
//! pointer under it, closes on a press on its scrim or Escape (where nothing opened in it, a select or a tooltip,
//! takes the key first), and puts focus in the search as it opens. It is a layer of the kit's (`Layer`): opened from a
//! dialog it is over it, with the keys and the focus, and gives focus back to what had it.
//!
//! Where it differs from the web, and why:
//! - It doesn't go back to its middle as it unmounts: what leaves a still copy behind for a closing dialog's fade is
//!   crate-private to `althar-kit`.
//! - A name is "cut" where the cell it sits in, as it was last laid out, is narrower than the name as its type sets it
//!   (the web asks the DOM for `scrollWidth > clientWidth`), and only then does hovering or focusing it say it in full.
//! - A pinned model's pin is drawn as the kit's outlined pin: the web fills it (`fill: currentColor`), which the kit's
//!   icons have no way to say yet.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaCurrent, AriaExt as _, Live},
    control::{Pointer, focus_as_drawn, focus_handle},
    css::{self, El, Latest, Module, State, el},
    dom::{Block, reveal_in_scroller},
    forced::{self, Kind},
    foundations::{Brand, BrandMark, Icon, IconName, keys},
    motion::{
        leave_behind::{Goes, modal_part},
        reduced_motion,
    },
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Align, InLayer, Kbd, Layer, LineInput, Model, ModelInfo, OnEscape, Pressable, Select,
        SelectOption, Tabbing as _, Tooltip, VisuallyHidden, WithOverlay, current_layer, loop_tab,
        roving::{Orientation, Roving},
    },
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    App, Bounds, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, Pixels, Point, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakFocusHandle, Window, accesskit,
    base::input::{InputEditorStyle, InputEvent, InputState},
    canvas_again, div,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/ModelBrowser/ModelBrowser.module.css");

/// An agent runtime on this machine. Its name is what a row shows; `how` only where something is off.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeInfo {
    pub id: SharedString,
    pub name: SharedString,
    /// Where it isn't in its normal state: signed out, out of usage.
    pub how: Option<SharedString>,
    /// Its mark. Without one, a generic plug.
    pub brand: Option<Brand>,
}

/// A change that didn't go through and was taken back, said in the foot until the next.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Failed {
    pub text: SharedString,
}

/// The words a consumer may give in place of the kit's (`Partial<ModelBrowserText>`'s plain ones).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelBrowserWords {
    pub title: Option<SharedString>,
    pub search: Option<SharedString>,
    pub filters: Option<SharedString>,
    pub all: Option<SharedString>,
    pub pinned: Option<SharedString>,
    pub connected: Option<SharedString>,
    pub connect: Option<SharedString>,
    pub no_context: Option<SharedString>,
    /// The heading over whose each model is.
    pub runtime_column: Option<SharedString>,
    pub r#move: Option<SharedString>,
    pub choose: Option<SharedString>,
    pub pin_verb: Option<SharedString>,
    pub foot: Option<SharedString>,
    pub retry: Option<SharedString>,
}

/// What a story's JSON gives the browser, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelBrowserProps {
    pub models: Vec<ModelInfo>,
    pub runtimes: Vec<RuntimeInfo>,
    /// The model in use, by id.
    pub value: SharedString,
    /// Your pinned models, by id.
    pub pins: Vec<SharedString>,
    /// The models switched off, by id: no plan picks them, and choosing one here waits until it is switched on again.
    pub blocked: Vec<SharedString>,
    pub failed: Option<Failed>,
    pub text: ModelBrowserWords,
}

type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Effort = Rc<dyn Fn(&ModelInfo) -> Option<SharedString>>;
type OnEffort = Rc<dyn Fn(SharedString, SharedString, &mut Window, &mut App)>;

/// All, pinned, or one runtime by id.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Pinned,
    Runtime(SharedString),
}

impl Filter {
    /// A filter as the rail's radio value.
    fn key(&self) -> String {
        match self {
            Filter::All => "all".into(),
            Filter::Pinned => "pinned".into(),
            Filter::Runtime(id) => format!("runtime:{id}"),
        }
    }
}

/// The rows shown for what is typed and filtered: usable before switched off, pinned first within each (the sort is
/// stable, so the rest keep their order).
pub fn rows_of(props: &ModelBrowserProps, needle: &str, filter: &Filter) -> Vec<ModelInfo> {
    let needle = needle.trim().to_lowercase();
    let runtime_name = |id: &SharedString| {
        props
            .runtimes
            .iter()
            .find(|runtime| &runtime.id == id)
            .map(|runtime| runtime.name.clone())
            .unwrap_or_else(|| id.clone())
    };
    let mut rows: Vec<ModelInfo> = props
        .models
        .iter()
        .filter(|m| match filter {
            Filter::All => true,
            Filter::Pinned => props.pins.contains(&m.id),
            Filter::Runtime(id) => &m.runtime == id,
        })
        .filter(|m| {
            needle.is_empty()
                || format!("{} {} {}", m.name, m.id, runtime_name(&m.runtime))
                    .to_lowercase()
                    .contains(&needle)
        })
        .cloned()
        .collect();
    rows.sort_by_key(|m| (props.blocked.contains(&m.id), !props.pins.contains(&m.id)));
    rows
}

/// Every model every connected runtime offers, searchable, with pins ([module docs](self)).
#[derive(IntoElement)]
pub struct ModelBrowser {
    id: ElementId,
    props: ModelBrowserProps,
    default_effort: Effort,
    on_pick: Option<On<SharedString>>,
    on_close: Option<Then>,
    on_toggle_pin: Option<On<SharedString>>,
    on_toggle_blocked: Option<On<SharedString>>,
    on_set_default_effort: Option<OnEffort>,
    on_connect: Option<Then>,
    on_retry: Option<Then>,
}

impl ModelBrowser {
    pub fn new(id: impl Into<ElementId>, props: ModelBrowserProps) -> ModelBrowser {
        ModelBrowser {
            id: id.into(),
            props,
            default_effort: Rc::new(|_| None),
            on_pick: None,
            on_close: None,
            on_toggle_pin: None,
            on_toggle_blocked: None,
            on_set_default_effort: None,
            on_connect: None,
            on_retry: None,
        }
    }

    /// A model's default effort, as you have set it or the runtime has it.
    pub fn default_effort(
        mut self,
        default_effort: impl Fn(&ModelInfo) -> Option<SharedString> + 'static,
    ) -> ModelBrowser {
        self.default_effort = Rc::new(default_effort);
        self
    }

    pub fn on_pick(mut self, on: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on));
        self
    }

    pub fn on_toggle_pin(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle_pin = Some(Rc::new(on));
        self
    }

    /// Switches a model off, or on again. Without it, there is no such control.
    pub fn on_toggle_blocked(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle_blocked = Some(Rc::new(on));
        self
    }

    pub fn on_set_default_effort(
        mut self,
        on: impl Fn(SharedString, SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_set_default_effort = Some(Rc::new(on));
        self
    }

    /// Add a runtime. Without it, there is no such row.
    pub fn on_connect(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_connect = Some(Rc::new(on));
        self
    }

    /// Makes again the change that didn't go through (`failed.retry`). Without it, no such button.
    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_retry = Some(Rc::new(on));
        self
    }
}

/// What the browser keeps across frames.
#[derive(Default)]
struct Kept {
    filter: Filter,
    /// The layer it is, from when focus went to the search as it opened.
    layer: Option<Layer>,
    /// What had focus then.
    opener: Option<WeakFocusHandle>,
}

/// How wide a cell was as it was last laid out, for what is cut short in it.
type Room = Rc<Cell<Option<f32>>>;

/// Where each model's cell was last drawn, by its id.
type Drawn = Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>;

impl RenderOnce for ModelBrowser {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let p = self.props.clone();
        let base = &words().kit.composer.model_browser(&keys::mod_key("P"));
        let text = |own: &Option<SharedString>, kit: &str| -> SharedString {
            own.clone().unwrap_or_else(|| kit.to_owned().into())
        };
        let t_search = text(&p.text.search, &base.search);
        let t_title = text(&p.text.title, &base.title);
        let t_filters = text(&p.text.filters, &base.filters);
        let t_all = text(&p.text.all, &base.all);
        let t_pinned = text(&p.text.pinned, &base.pinned);
        let t_connected = text(&p.text.connected, &base.connected);
        let t_connect = text(&p.text.connect, &base.connect);
        let t_no_context = text(&p.text.no_context, &base.no_context);
        let t_move = text(&p.text.r#move, &base.r#move);
        let t_choose = text(&p.text.choose, &base.choose);
        let t_pin_verb = text(&p.text.pin_verb, &base.pin_verb);
        let t_foot = text(&p.text.foot, &base.foot);
        let t_retry = text(&p.text.retry, &base.retry);

        let kept = window.use_passing_state((id.clone(), "kept"), cx, |window, cx| {
            // Gone, it gives focus back, unless what is drawn now has taken it.
            let me = cx.entity();
            window
                .observe_release(&me, cx, |kept: &mut Kept, window, cx| {
                    kept.layer = None;
                    let taken = (window.focused(cx)).is_some_and(|focus| focus.is_rendered(window));
                    if let Some(opener) = kept.opener.take().and_then(|opener| opener.upgrade())
                        && !taken
                    {
                        opener.focus(window, cx);
                    }
                })
                .detach();
            Kept::default()
        });
        let filter = kept.read(cx).filter.clone();

        // The search: one line of text, typed in as it opens.
        let search = window.use_keyed_state((id.clone(), "search"), cx, {
            let placeholder = t_search.clone();
            move |window, cx| InputState::new(window, cx).placeholder(placeholder)
        });
        let heard = window.use_keyed_state((id.clone(), "heard"), cx, |_, _| None);
        if heard.read(cx).is_none() {
            let subscription = window.subscribe(&search, cx, |_, event, window, _| {
                if matches!(event, InputEvent::Change) {
                    window.refresh();
                }
            });
            heard.update(cx, |heard, _| *heard = Some(subscription));
        }
        {
            let theme = cx.theme().tokens;
            search.update(cx, |input, _| {
                input.set_editor_style(InputEditorStyle {
                    foreground: colour(theme.t_1),
                    muted_foreground: colour(theme.t_3),
                    caret: colour(theme.t_1),
                    selection: colour(theme.selection),
                    diagnostics: althar_kit::spelling::marks(),
                    ..InputEditorStyle::default()
                })
            });
        }
        let query = search.read(cx).value();
        let search_focus = {
            use gpui_kit::Focusable as _;
            search.read(cx).focus_handle(cx)
        };
        let close: Then = self.on_close.clone().unwrap_or_else(|| Rc::new(|_, _| {}));
        // It is over what it was opened from, and keeps the focus in it.
        let content = focus_handle(&(id.clone(), "content").into(), window, cx);
        let on_escape: OnEscape = {
            let close = close.clone();
            Rc::new(move |_, window, cx| {
                close(window, cx);
                true
            })
        };
        let layer = kept.read(cx).layer.clone();
        let layer = match layer {
            Some(layer) => {
                layer.on_escape(on_escape, cx);
                layer
            }
            None => {
                let layer = Layer::open(current_layer(), on_escape, window, cx);
                layer.traps_focus(&content, cx);
                let opener = window.focused(cx).map(|focus| focus.downgrade());
                kept.update(cx, |kept, _| {
                    kept.layer = Some(layer.clone());
                    kept.opener = opener;
                });
                focus_as_drawn(&search_focus, window, cx);
                layer
            }
        };

        let rows = rows_of(&p, &query, &filter);
        let marked = rows.iter().any(|m| m.mark.is_some());
        let has_context = rows.iter().any(|m| m.context.is_some());
        let count = rows.len();

        // Where the keys go: each row's use button, and the row they are in.
        let uses: Vec<FocusHandle> = rows
            .iter()
            .map(|m| focus_handle(&(id.clone(), format!("use-{}", m.id)).into(), window, cx))
            .collect();
        let row_focus: Vec<FocusHandle> = rows
            .iter()
            .map(|m| focus_handle(&(id.clone(), format!("row-{}", m.id)).into(), window, cx))
            .collect();

        let pick: On<SharedString> = self
            .on_pick
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let toggle_pin: On<SharedString> = self
            .on_toggle_pin
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _, _| {}));

        // Where each model's button is drawn, and the list they scroll in: an arrow brings the one it goes to into sight.
        let scroll = window
            .use_keyed_state((id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let drawn: Drawn = window
            .use_keyed_state((id.clone(), "drawn"), cx, |_, _| Drawn::default())
            .read(cx)
            .clone();

        // The arrows move from the search into the list and along it; a select in a row handles its own, so only a
        // key that falls where focus is the search or a model's button is taken.
        let on_keys = {
            let rows_drawn: Vec<SharedString> = rows.iter().map(|m| m.id.clone()).collect();
            let (uses, rows_ids, blocked, row_focus) = (
                uses.clone(),
                rows.iter().map(|m| m.id.clone()).collect::<Vec<_>>(),
                p.blocked.clone(),
                row_focus.clone(),
            );
            let (search_focus, pick, toggle_pin) =
                (search_focus.clone(), pick.clone(), toggle_pin.clone());
            let shows = {
                let (scroll, drawn, uses) = (scroll.clone(), drawn.clone(), uses.clone());
                move |focus: &FocusHandle, window: &mut Window| {
                    let at = uses.iter().position(|one| one == focus);
                    let drawn = drawn.borrow();
                    let Some(bounds) = at.and_then(|at| drawn.get(&rows_drawn[at])) else {
                        return;
                    };
                    // As a browser's focus does: one out of sight comes to the middle, one cut at an edge just in.
                    let room = scroll.bounds();
                    let block = match bounds.bottom() <= room.top() || bounds.top() >= room.bottom()
                    {
                        true => Block::Center,
                        false => Block::Nearest,
                    };
                    reveal_in_scroller(&scroll, *bounds, block);
                    window.refresh();
                }
            };
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = event.keystroke.key.as_str();
                let modifiers = event.keystroke.modifiers;
                // A model switched off can't be used: the arrows pass over it.
                let usable: Vec<&FocusHandle> = uses
                    .iter()
                    .zip(&rows_ids)
                    .filter(|(_, id)| !blocked.contains(id))
                    .map(|(focus, _)| focus)
                    .collect();
                let at = usable.iter().position(|focus| focus.is_focused(window));
                let on_search = search_focus.is_focused(window);
                match key {
                    "down" if !modifiers.modified() && (on_search || at.is_some()) => {
                        let next = at
                            .map_or(0, |at| at + 1)
                            .min(usable.len().saturating_sub(1));
                        if let Some(focus) = usable.get(next) {
                            focus.focus(window, cx);
                            shows(focus, window);
                        }
                        cx.stop_propagation();
                    }
                    "up" if !modifiers.modified() && (on_search || at.is_some()) => {
                        match at {
                            Some(at) if at > 0 => {
                                usable[at - 1].focus(window, cx);
                                shows(usable[at - 1], window);
                            }
                            _ => search_focus.focus(window, cx),
                        }
                        cx.stop_propagation();
                    }
                    "enter" if !modifiers.modified() && on_search => {
                        // The first that can be used: one switched off is never picked, by a press or a key.
                        let first = rows_ids.iter().find(|id| !blocked.contains(id));
                        if let Some(first) = first {
                            pick(first.clone(), window, cx);
                            cx.stop_propagation();
                        }
                    }
                    "p" if keys::command_down(&modifiers) => {
                        let at = row_focus
                            .iter()
                            .position(|focus| focus.contains_focused(window, cx));
                        if let Some(at) = at {
                            toggle_pin(rows_ids[at].clone(), window, cx);
                            cx.stop_propagation();
                        }
                    }
                    _ => {}
                }
            }
        };

        // The rail: all, pinned, and each runtime, one filter at a time, as a radio group.
        let mut rail_items: Vec<(Filter, SharedString, usize, RailMark)> = vec![
            (
                Filter::All,
                t_all.clone(),
                p.models.len(),
                RailMark::Icon(IconName::Work),
            ),
            (
                Filter::Pinned,
                t_pinned.clone(),
                p.pins.len(),
                RailMark::Icon(IconName::Pin),
            ),
        ];
        for runtime in &p.runtimes {
            rail_items.push((
                Filter::Runtime(runtime.id.clone()),
                runtime.name.clone(),
                p.models.iter().filter(|m| m.runtime == runtime.id).count(),
                match runtime.brand {
                    Some(brand) => RailMark::Brand(brand),
                    None => RailMark::Icon(IconName::Plug),
                },
            ));
        }
        let rail_focuses: Vec<FocusHandle> = rail_items
            .iter()
            .map(|(filter, ..)| {
                focus_handle(
                    &(id.clone(), format!("rail-{}", filter.key())).into(),
                    window,
                    cx,
                )
            })
            .collect();
        let choose_filter: On<usize> = {
            let (kept, filters) = (
                kept.clone(),
                rail_items
                    .iter()
                    .map(|item| item.0.clone())
                    .collect::<Vec<_>>(),
            );
            Rc::new(move |index, window, cx| {
                kept.update(cx, |kept, _| kept.filter = filters[index].clone());
                window.refresh();
            })
        };
        let roving = Roving {
            focuses: rail_focuses.clone(),
            enabled: (0..rail_items.len()).collect(),
            choose: choose_filter.clone(),
            orientation: Orientation::Vertical,
        };
        let checked = rail_items
            .iter()
            .position(|item| item.0 == filter)
            .unwrap_or(0);
        let mut rail_els: Vec<El> = Vec::new();
        for (index, (_, name, n, mark)) in rail_items.iter().enumerate() {
            if index == 2 {
                rail_els.push(el(&STYLES, "railKey").tag("span").text(t_connected.clone()));
            }
            rail_els.push(
                RailButton {
                    id: (id.clone(), format!("rail-{index}")).into(),
                    index,
                    name: name.clone(),
                    n: *n,
                    mark: *mark,
                    checked: index == checked,
                    focus: rail_focuses[index].clone(),
                    roving: roving.clone(),
                }
                .make(window, cx),
            );
        }
        let rail = el(&STYLES, "rail")
            .child(
                // `display: contents` on the web; a role can't ride an element that has no box here, so the group is
                // the column its buttons were laid out in.
                el(&STYLES, "railGroup")
                    .style("display", "flex")
                    .style("flex-direction", "column")
                    .style("gap", "1px")
                    .style("flex", "none")
                    .on(div()
                        .id((id.clone(), "filters"))
                        .role(Role::RadioGroup)
                        .aria_label(t_filters.clone()))
                    .observed()
                    .children(rail_els),
            )
            .when_some(self.on_connect.clone(), |rail, on| {
                let id: ElementId = (id.clone(), "connect").into();
                let (root, pointer) = Pressable {
                    on_click: Some(Rc::new(move |_, window, cx| on(window, cx))),
                    ..Pressable::new(
                        id.clone(),
                        t_connect.clone(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                rail.child(
                    el(&STYLES, "railButton add")
                        .tag("button")
                        .id(id)
                        .pointer(pointer)
                        .on(root)
                        .observed()
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Plus).size(12.)),
                        )
                        .child(El::new().tag("span").text(t_connect.clone())),
                )
            });

        // The columns: a heading to a column that has something in it.
        let cols = el(&STYLES, "cols")
            .attr("aria-hidden", "true")
            .child(El::new().tag("span").text(base.columns.model.clone()))
            .child(
                el(&STYLES, "colAgent")
                    .tag("span")
                    .text(text(&p.text.runtime_column, &base.columns.runtime)),
            )
            .when(has_context, |cols| {
                cols.child(
                    el(&STYLES, "colContext")
                        .tag("span")
                        .text(base.columns.context.clone()),
                )
            })
            .child(El::new().tag("span").text(base.columns.effort.clone()))
            .child(El::new().tag("span"));

        // The rows, each kept as it was while what it says is the same.
        let live = Latest::of(
            (id.clone(), "handlers"),
            RowHandlers {
                pick: pick.clone(),
                toggle_pin: toggle_pin.clone(),
                toggle_blocked: self.on_toggle_blocked.clone(),
                set_default_effort: self.on_set_default_effort.clone(),
            },
            window,
            cx,
        );
        let mut list = el(&STYLES, "list")
            .tag("ul")
            .on(div()
                .id((id.clone(), "list"))
                .role(Role::List)
                .aria_label(SharedString::from(base.count(count as f64))))
            .observed();
        for (index, m) in rows.iter().enumerate() {
            let row = Row {
                id: id.clone(),
                runtime: p.runtimes.iter().find(|r| r.id == m.runtime).cloned(),
                pinned: p.pins.contains(&m.id),
                off: p.blocked.contains(&m.id),
                in_use: m.id == p.value,
                level: (self.default_effort)(m),
                has_context,
                no_context: t_no_context.clone(),
                marked,
                blocks: self.on_toggle_blocked.is_some(),
                model: m.clone(),
            };
            let (uses, focus) = (uses[index].clone(), row_focus[index].clone());
            let (key, live, drawn) = (row.clone(), live.clone(), drawn.clone());
            list = list.element(css::kept(
                (id.clone(), format!("row-of-{}", m.id)),
                key,
                move |window, cx| {
                    let (row, live) = (row.clone(), live.clone());
                    row.draw(uses.clone(), focus.clone(), live, drawn.clone(), window, cx)
                },
            ));
        }
        let said =
            (!query.trim().is_empty()).then(|| VisuallyHidden::new(base.count(count as f64)));
        let results = el(&STYLES, "results")
            .id((id.clone(), "results"))
            .on(div().id((id.clone(), "results")).track_scroll(&scroll))
            .when(has_context, |results| results.attr("data-context", ""))
            .child(cols)
            .child(
                El::new()
                    .tag("span")
                    .live((id.clone(), "found"))
                    .style("position", "absolute")
                    .when_some(said, |span, said| span.element(said)),
            )
            .child(list)
            .when(count == 0, |results| {
                results.child(
                    el(&STYLES, "empty")
                        .tag("p")
                        .text(base.empty(query.trim()).to_owned()),
                )
            });

        // The foot: the keys, and a change that didn't go through, said in the room the hint keeps.
        let failed = p.failed.clone();
        let foot_right = el(&STYLES, "footRight")
            .tag("span")
            .when(failed.is_some(), |right| right.class(&STYLES, "failed"))
            .on(div().id((id.clone(), "status")).role(Role::Status))
            .finish(|status| {
                status
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            });
        let foot_right = match failed {
            Some(failed) => {
                let retry = self.on_retry.clone().map(|on| {
                    let id: ElementId = (id.clone(), "retry").into();
                    let (root, pointer) = Pressable {
                        on_click: Some(Rc::new(move |_, window, cx| on(window, cx))),
                        ..Pressable::new(
                            id.clone(),
                            t_retry.clone(),
                            forced::take(Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    el(&STYLES, "retry")
                        .tag("button")
                        .id(id)
                        .pointer(pointer)
                        .on(root)
                        .observed()
                        .text(t_retry.clone())
                });
                foot_right
                    .text(failed.text)
                    .when_some(retry, |right, retry| right.child(retry))
            }
            None => foot_right.child(
                El::new()
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(t_foot.clone()),
            ),
        };
        let hidden = |el: El| el.attr("aria-hidden", "true");
        let foot = el(&STYLES, "foot")
            .child(hidden(
                El::new()
                    .tag("span")
                    .element(Kbd::new(base.keys.up.clone()))
                    .element(Kbd::new(base.keys.down.clone()))
                    .text(format!(" {t_move}")),
            ))
            .child(hidden(
                El::new()
                    .tag("span")
                    .element(Kbd::new(base.keys.enter.clone()))
                    .text(format!(" {t_choose}")),
            ))
            .child(hidden(
                El::new()
                    .tag("span")
                    .element(Kbd::new(base.keys.pin.clone()))
                    .text(format!(" {t_pin_verb}")),
            ))
            .child(foot_right);

        let search_row = el(&STYLES, "search")
            .state(
                State::FocusWithin,
                search_focus.contains_focused(window, cx),
            )
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Search).size(14.)),
            )
            .child(
                El::new()
                    .tag("input")
                    .attr("type", "search")
                    .on(div()
                        .id((id.clone(), "searchbox"))
                        .role(Role::SearchInput)
                        .aria_label(t_search.clone())
                        .when(!query.is_empty(), |field| field.aria_value(query.clone()))
                        .when(!t_search.is_empty(), |field| {
                            field.aria_placeholder(t_search.clone())
                        })
                        .flex()
                        .items_center()
                        .min_w(px(0.)))
                    .finish({
                        // The input's focus is the search's: gpui-base's input has no node of its own.
                        let focus = search_focus.clone();
                        move |host| {
                            althar_kit::observe::say_focus(focus.clone());
                            althar_kit::aria::AriaExt::aria(host, Default::default())
                                .focused_by(&focus)
                                .observe()
                                .into_any_element()
                        }
                    })
                    .element(LineInput::new(&search)),
            )
            .element(Kbd::new(base.keys.escape.clone()));

        // Drawn as the web's portal is: over the page, laid out in the window, a scrim and the box in it.
        let viewport = window.viewport_size();
        // Its scrim is all of the window: a press on it is this one's, and not outside what it was opened from.
        layer.set_bounds(Bounds::new(Point::default(), viewport));
        let dialog_id: ElementId = (id.clone(), "dialog").into();
        let goes = Goes {
            shrinks: !reduced_motion(cx),
            across: -0.5,
            ..Goes::fading("dialog")
        };
        let (box_of, scrim_of) = (id.clone(), id.clone());
        let dialog = el(&STYLES, "dialog")
            .id(dialog_id.clone())
            .on(div()
                .id(dialog_id)
                .role(Role::Dialog)
                .aria_label(t_title.clone())
                .track_focus(&content)
                .capture_key_down(on_keys)
                .on_tab(
                    {
                        let content = content.clone();
                        move |back, window, cx| {
                            loop_tab(&content, back, window, cx);
                        }
                    },
                    cx,
                )
                // The scrim hears a press outside the box, not one in it.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()))
            // A modal dialog hides the page under it from assistive technology, as Radix's does.
            .finish(move |host| {
                althar_kit::observe::say_part("dialog");
                let host = althar_kit::aria::AriaExt::aria(
                    host,
                    althar_kit::aria::Aria {
                        covers: true,
                        ..Default::default()
                    },
                )
                .observe();
                modal_part(box_of, goes, host).into_any_element()
            })
            // Radix's title, in `VisuallyHidden`: a pixel pulled out of the flow, its `h2` below it, clipped away, with
            // the box Chromium gives one (1px wide, 1.5em of 13px high at the root's line height, 0.83em above).
            .element(
                div()
                    .absolute()
                    .top(px(-1.))
                    .left(px(-1.))
                    .size(px(1.))
                    .overflow_hidden()
                    .child(
                        div()
                            .id((id.clone(), "title"))
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(t_title.clone())
                            .mt(px(16.185))
                            .w(px(1.))
                            .h(px(28.275))
                            .child(t_title.clone())
                            .observe(),
                    ),
            )
            .child(search_row)
            .child(el(&STYLES, "body").child(rail).child(results))
            .child(foot);
        let portal = El::new()
            .id((id.clone(), "portal"))
            .on(div()
                .id((id.clone(), "portal"))
                .absolute()
                .top_0()
                .left_0()
                .w(viewport.width)
                .h(viewport.height)
                // The page under it takes no pointer while it is open.
                .occlude()
                .on_mouse_down(MouseButton::Left, {
                    let close = close.clone();
                    move |_, window, cx| close(window, cx)
                }))
            .child(
                el(&STYLES, "overlay")
                    .id((id.clone(), "scrim"))
                    .on(div().id((id.clone(), "scrim")))
                    .finish(move |scrim| {
                        let goes = Goes::fading("overlay");
                        modal_part(scrim_of, goes, scrim.part("overlay")).into_any_element()
                    }),
            )
            .child(dialog);
        WithOverlay::new(
            id.clone(),
            div().size(px(0.)),
            Some(InLayer::new(Some(layer), portal).into_any_element()),
            althar_tokens::Z_DIALOG,
        )
    }
}

/// What a row does when it is pressed: the browser's own, as it was last drawn.
#[derive(Clone)]
struct RowHandlers {
    pick: On<SharedString>,
    toggle_pin: On<SharedString>,
    toggle_blocked: Option<On<SharedString>>,
    set_default_effort: Option<OnEffort>,
}

/// A model's row: all it is drawn from.
#[derive(Clone, PartialEq)]
struct Row {
    id: ElementId,
    model: ModelInfo,
    runtime: Option<RuntimeInfo>,
    pinned: bool,
    off: bool,
    in_use: bool,
    level: Option<SharedString>,
    /// Some model listed says its context, and what one that doesn't says.
    has_context: bool,
    no_context: SharedString,
    /// Some model listed has a mark.
    marked: bool,
    /// It can be switched off.
    blocks: bool,
}

impl Row {
    fn draw(
        self,
        uses: FocusHandle,
        row_focus: FocusHandle,
        live: Latest<RowHandlers>,
        drawn: Drawn,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let base = &words().kit.composer.model_browser(&keys::mod_key("P"));
        let Row {
            id,
            model: m,
            runtime,
            pinned,
            off,
            in_use,
            level,
            has_context,
            no_context: t_no_context,
            marked,
            blocks,
        } = self;
        let runtime = runtime.as_ref();
        let row_id: ElementId = (id.clone(), format!("li-{}", m.id)).into();
        let via_text: SharedString = match runtime {
            // As the accessible name joins block text: a space between the runtime and what is off with it.
            Some(runtime) => match &runtime.how {
                Some(how) => format!("{} {}", runtime.name, how).into(),
                None => runtime.name.clone(),
            },
            None => m.runtime.clone(),
        };
        let ctx_text: SharedString = match m.context {
            None => t_no_context.clone(),
            Some(n) => base.context(n).into(),
        };
        let describe: SharedString = if has_context {
            format!("{via_text} {ctx_text}").into()
        } else {
            via_text.clone()
        };

        // The model's button: its mark and name, how it is reached the runtime column's to say.
        let use_id: ElementId = (id.clone(), format!("use-btn-{}", m.id)).into();
        let (root, pointer) = Pressable {
            disabled: off,
            focus: Some(uses.clone()),
            description: Some(describe),
            on_click: {
                let (live, mid) = (live.clone(), m.id.clone());
                Some(Rc::new(move |_, window, cx| {
                    (live.get().pick)(mid.clone(), window, cx)
                }))
            },
            ..Pressable::new(
                use_id.clone(),
                base.r#use(&m.name, in_use).into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        let unmarked = marked && m.mark.is_none();
        let mut shown = m.clone();
        shown.via = None;
        let use_button = el(&STYLES, "use")
            .tag("button")
            .when(unmarked, |button| button.class(&STYLES, "unmarked"))
            .attr("data-use", "")
            // As wide as its name, which spills into the next column where it is long, as Chromium sizes one.
            .style("flex-shrink", "0")
            .id(use_id.clone())
            .pointer(pointer)
            .on(root)
            .finish(move |button| {
                button
                    .aria(Aria {
                        disabled: off,
                        current: in_use.then_some(AriaCurrent::True),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .element({
                // Quieter than its row where it is switched off, so a part of its own.
                let part: ElementId = (use_id.clone(), "model").into();
                Model::new(part.clone(), shown)
                    .min_w(px(0.))
                    .when(off, |model| model.opacity(0.5))
                    .el()
                    .id(part.clone())
                    .on(div().id(part))
                    .finish(|host| host.part("model").into_any_element())
            });

        // The full name where the row has had to cut it short.
        let room: Room = window
            .use_keyed_state((id.clone(), format!("room-{}", m.id)), cx, |_, _| {
                Rc::new(Cell::new(None))
            })
            .read(cx)
            .clone();
        let whole = name_width(&m.name, window);
        let beside = if unmarked || m.mark.is_some() {
            10. + 14. + 5.
        } else {
            10.
        };
        let cut = room.get().is_some_and(|room| whole + beside > room + 0.5);
        let measure = {
            let (room, model) = (room.clone(), m.id.clone());
            canvas_again(
                move |bounds: Bounds<Pixels>, window, _| {
                    drawn.borrow_mut().insert(model.clone(), bounds);
                    // The row is drawn by it, and as it was until it says so.
                    let now = Some(f32::from(bounds.size.width));
                    if room.replace(now) != now {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        // A button is as wide as what it holds, a `display: flex` one too, and its name still gives way past
        // the cell: the cell a row of its own, in which the button is an item.
        let cell = el(&STYLES, "name")
            .tag("span")
            .style("display", "flex")
            .child(use_button)
            .element(measure)
            .into_any_element();
        let name_cell = Tooltip::new(
            (id.clone(), format!("name-tip-{}", m.id)),
            cell,
            m.name.clone(),
        )
        .focus(&uses)
        .shut(!cut);

        let effort = if m.efforts.is_empty() {
            el(&STYLES, "none").tag("span").text("—")
        } else {
            let current = level.clone().or_else(|| m.efforts.first().cloned());
            let (live, mid) = (live.clone(), m.id.clone());
            El::new().element(
                Select::new(
                    (id.clone(), format!("effort-{}", m.id)),
                    m.efforts
                        .iter()
                        .map(|level| SelectOption {
                            value: level.clone(),
                            label: level.clone(),
                            disabled: false,
                        })
                        .collect(),
                    current,
                )
                .label(base.default_effort(&m.name))
                .width(104.)
                .on_change(move |level, window, cx| {
                    if let Some(on) = live.get().set_default_effort {
                        on(mid.clone(), level, window, cx);
                    }
                }),
            )
        };

        let block = blocks.then(|| {
            let live = live.clone();
            let mid = m.id.clone();
            PinButton {
                id: (id.clone(), format!("block-{}", m.id)).into(),
                name: base.block(&m.name).into(),
                tip: base.block_title(off).into(),
                kbd: None,
                icon: IconName::Stop,
                pressed: off,
                blocking: true,
                on: Rc::new(move |window, cx| {
                    if let Some(on) = live.get().toggle_blocked {
                        on(mid.clone(), window, cx);
                    }
                }),
            }
            .make(window, cx)
        });
        let pin = {
            let (live, mid) = (live.clone(), m.id.clone());
            PinButton {
                id: (id.clone(), format!("pin-{}", m.id)).into(),
                name: base.pin(&m.name).into(),
                tip: base.pin_title(pinned).into(),
                kbd: Some(base.keys.pin.clone().into()),
                icon: IconName::Pin,
                pressed: pinned,
                blocking: false,
                on: Rc::new(move |window, cx| (live.get().toggle_pin)(mid.clone(), window, cx)),
            }
            .make(window, cx)
        };

        let focus_within = row_focus.contains_focused(window, cx);
        el(&STYLES, "row")
            .tag("li")
            .when(off, |row| row.class(&STYLES, "off"))
            .when(in_use, |row| row.class(&STYLES, "current"))
            .attr("data-id", m.id.clone())
            .state(State::FocusWithin, focus_within)
            .id(row_id.clone())
            .on(div()
                .id(row_id)
                .role(Role::ListItem)
                .track_focus(&row_focus.clone().tab_stop(false)))
            .observed()
            .element(name_cell)
            .child(
                el(&STYLES, "via")
                    .tag("span")
                    .text(runtime.map_or(m.runtime.clone(), |r| r.name.clone()))
                    .when_some(runtime.and_then(|r| r.how.clone()), |via, how| {
                        via.child(El::new().tag("span").text(how))
                    }),
            )
            .when(has_context, |row| {
                row.child(el(&STYLES, "ctx").tag("span").text(ctx_text.clone()))
            })
            .child(effort)
            .child(
                el(&STYLES, "actions")
                    .tag("span")
                    .when_some(block, |actions, block| actions.child(block))
                    .child(pin),
            )
    }
}

/// How wide a model's name is as its button sets it (11.5px, weight 500).
fn name_width(name: &SharedString, window: &mut Window) -> f32 {
    let mut style = window.text_style();
    style.font_weight = gpui_kit::FontWeight::MEDIUM;
    let run = style.to_run(name.len());
    f32::from(
        window
            .text_system()
            .layout_line(name.clone(), px(11.5), &[run], None)
            .width,
    )
}

/// A rail's mark: an icon, or a runtime's brand.
#[derive(Clone, Copy)]
enum RailMark {
    Icon(IconName),
    Brand(Brand),
}

/// One of the rail's filters: a radio.
struct RailButton {
    id: ElementId,
    index: usize,
    name: SharedString,
    n: usize,
    mark: RailMark,
    checked: bool,
    focus: FocusHandle,
    roving: Roving,
}

impl RailButton {
    fn make(self, window: &mut Window, cx: &mut App) -> El {
        let RailButton {
            id,
            index,
            name,
            n,
            mark,
            checked,
            focus,
            roving,
        } = self;
        let forced = forced::take(
            Kind::new("button")
                .role("radio")
                .attr("aria-checked", if checked { "true" } else { "false" }),
        );
        let pointer = Pointer::read(&id, &focus, forced, window, cx);
        let (choose, keys, space) = (roving.clone(), roving.clone(), roving);
        let host = div()
            .id(id.clone())
            .role(Role::RadioButton)
            .aria_label(SharedString::from(format!("{name} {n}")))
            .aria_toggled(if checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            })
            .track_focus(&focus.tab_stop(checked))
            .on_click(move |event, window, cx| {
                if !event.is_keyboard() {
                    (choose.choose)(index, window, cx);
                }
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| keys.key(index, event, window, cx))
            .on_key_up(move |event: &gpui_kit::KeyUpEvent, window, cx| {
                if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                    (space.choose)(index, window, cx);
                }
            });
        let host = Pointer::track(&id, host, window, cx);
        el(&STYLES, "railButton")
            .tag("button")
            .attr("role", "radio")
            .attr("data-state", if checked { "checked" } else { "unchecked" })
            .id(id)
            .pointer(pointer)
            .on(host)
            .observed()
            .child(match mark {
                RailMark::Icon(icon) => El::new().tag("svg").styling(Icon::new(icon).size(12.)),
                RailMark::Brand(brand) => El::new()
                    .tag("svg")
                    .styling(BrandMark::new(brand).size(12.)),
            })
            .child(El::new().tag("span").text(name))
            .child(el(&STYLES, "railN").tag("span").text(n.to_string()))
    }
}

/// A toggle at a row's end, pinning it or switching it off, with the tooltip that names it.
struct PinButton {
    id: ElementId,
    name: SharedString,
    tip: SharedString,
    kbd: Option<SharedString>,
    icon: IconName,
    pressed: bool,
    /// Switching off, drawn outlined where pressed.
    blocking: bool,
    on: Then,
}

impl PinButton {
    fn make(self, window: &mut Window, cx: &mut App) -> El {
        let on = self.on.clone();
        let focus = focus_handle(&(self.id.clone(), "focus").into(), window, cx);
        let (root, pointer) = Pressable {
            pressed: Some(self.pressed),
            focus: Some(focus.clone()),
            on_click: Some(Rc::new(move |_, window, cx| on(window, cx))),
            ..Pressable::new(
                self.id.clone(),
                self.name,
                forced::take(Kind::new("button").attr("aria-label", "")),
            )
        }
        .build(window, cx);
        let button = el(&STYLES, if self.blocking { "pin block" } else { "pin" })
            .tag("button")
            .attr("aria-pressed", if self.pressed { "true" } else { "false" })
            .id(self.id.clone())
            .pointer(pointer)
            .on(root)
            .observed()
            .child(
                El::new().tag("svg").styling(
                    Icon::new(self.icon)
                        .size(13.)
                        .filled(self.pressed && !self.blocking),
                ),
            )
            .into_any_element();
        let mut tip = Tooltip::new((self.id.clone(), "tip"), button, self.tip)
            .align(Align::End)
            .focus(&focus);
        if let Some(kbd) = self.kbd {
            tip = tip.kbd(kbd);
        }
        El::new().element(tip)
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/ModelBrowser/ModelBrowser.test.tsx`: it starts in the search, searches and uses the
    //! first on Enter, lists the usable first and pinned first, filters, moves with the arrows and pins with ⌘P, picks,
    //! pins, connects and closes, names an unknown runtime by its id, and says nothing beside a name but what is off.
    //! The web's two that say a name cut short in full on hover and focus tell the DOM every name is cut
    //! (`scrollWidth`); here a name too long for its cell is laid out and cut, and a whole one says nothing more.

    use std::{cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::{VisualTestContext, accesskit::Role, point};

    use super::*;
    use crate::harness::{app, frame, keys, open, with_role, words_of};

    type Calls = Rc<RefCell<Vec<String>>>;

    fn props(pins: &[&str], blocked: &[&str], runtimes: &[&str]) -> ModelBrowserProps {
        let model = |id: &str,
                     name: &str,
                     runtime: &str,
                     context: Option<f64>,
                     efforts: &[&str]| {
            serde_json::json!({
                "id": id, "name": name, "short": name, "runtime": runtime, "context": context, "efforts": efforts
            })
        };
        let all = [
            (
                "claude-opus-5",
                "Claude Opus 5",
                "claude-code",
                Some(1000.),
                &["Low", "High"][..],
            ),
            (
                "claude-haiku-4-5",
                "Claude Haiku 4.5",
                "claude-code",
                Some(200.),
                &["Low", "High"],
            ),
            (
                "gpt-5.2-codex",
                "GPT-5.2 Codex",
                "codex",
                Some(400.),
                &["High"],
            ),
            ("kimi-k2", "Kimi K2", "openrouter", Some(256.), &[]),
            ("qwen3-coder", "Qwen3 Coder 30B", "ollama", Some(128.), &[]),
            ("some-new-model", "some-new-model", "ollama", None, &[]),
        ];
        let runtime = |id: &str, name: &str| serde_json::json!({ "id": id, "name": name });
        let known = [
            ("claude-code", "Claude Code"),
            ("codex", "Codex"),
            ("openrouter", "OpenRouter"),
            ("ollama", "Ollama"),
        ];
        serde_json::from_value(serde_json::json!({
            "models": all.iter().map(|m| model(m.0, m.1, m.2, m.3, m.4)).collect::<Vec<_>>(),
            "runtimes": known
                .iter()
                .filter(|r| runtimes.is_empty() || runtimes.contains(&r.0))
                .map(|r| runtime(r.0, r.1))
                .collect::<Vec<_>>(),
            "value": "claude-opus-5",
            "pins": pins,
            "blocked": blocked,
        }))
        .unwrap()
    }

    fn browser(props: ModelBrowserProps, calls: &Calls) -> ModelBrowser {
        let (pick, close, pin, connect) =
            (calls.clone(), calls.clone(), calls.clone(), calls.clone());
        ModelBrowser::new("browser", props)
            .default_effort(|m| m.efforts.last().cloned())
            .on_pick(move |id, _, _| pick.borrow_mut().push(format!("pick {id}")))
            .on_close(move |_, _| close.borrow_mut().push("close".into()))
            .on_toggle_pin(move |id, _, _| pin.borrow_mut().push(format!("pin {id}")))
            .on_connect(move |_, _| connect.borrow_mut().push("connect".into()))
    }

    fn shown(props: ModelBrowserProps) -> (&'static mut VisualTestContext, Calls) {
        let app = Box::leak(Box::new(app()));
        let calls = Calls::default();
        let draw = calls.clone();
        let cx = open(app, move |_, _| {
            browser(props.clone(), &draw).into_any_element()
        });
        frame(cx);
        frame(cx);
        (cx, calls)
    }

    /// The headings over the columns stay as more models than fit go by under them.
    #[test]
    fn keeps_the_headings_in_sight_as_the_models_scroll() {
        let mut many = props(&[], &[], &[]);
        many.models = (0..40)
            .map(|at| {
                let mut one = many.models[at % many.models.len()].clone();
                one.id = format!("model-{at}").into();
                one.name = format!("Model {at}").into();
                one
            })
            .collect();
        let (cx, _) = shown(many);
        let at = |cx: &mut VisualTestContext, words: &str| {
            cx.update(|window, _| {
                let lines = althar_kit::observe::painted_text(window);
                let line = lines.iter().find(|line| line.text.as_ref() == words);
                line.map(|line| line.bounds.origin)
            })
            .unwrap_or_else(|| panic!("no {words:?}"))
        };
        // It has opened.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        frame(cx);
        let (heading, row) = (at(cx, "Default effort"), at(cx, "Model 3"));
        let over = row + point(px(4.), px(4.));
        cx.simulate_mouse_move(over, None, gpui_kit::Modifiers::none());
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: over,
            delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-60.))),
            ..Default::default()
        });
        frame(cx);
        assert_eq!(at(cx, "Model 3"), row - point(px(0.), px(60.)));
        assert_eq!(at(cx, "Default effort"), heading);
    }

    /// How many parts are drawn anew by `act`, with nothing stale in what the window shows after it.
    fn anew(cx: &mut VisualTestContext, act: impl FnOnce(&mut VisualTestContext)) -> usize {
        cx.update(|window, cx| {
            window.keep_painted_text(false);
            window.draw(cx).clear(cx);
        });
        let before = cx.update(|window, _| window.kept_counts().0);
        act(cx);
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let drawn = window.kept_counts().0 - before;
            assert_eq!(window.stale_in_frame(cx), None);
            drawn
        })
    }

    #[test]
    fn a_row_is_drawn_alone() {
        let (cx, _) = shown(props(&[], &[], &["claude-code", "codex"]));
        assert_eq!(anew(cx, |_| {}), 0, "nothing changed");
        let at = middle("Pin GPT-5.2 Codex", Role::Button, cx);
        let over = anew(cx, |cx| {
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none())
        });
        assert!(
            (1..=2).contains(&over),
            "the row the pointer came over, in {over}"
        );
        assert_eq!(anew(cx, |_| {}), 0, "and at rest over it, none");
    }

    fn uses(cx: &mut VisualTestContext) -> Vec<String> {
        with_role(Role::Button, cx)
            .iter()
            .filter_map(|n| n.node.label().map(str::to_owned))
            .filter(|name| name.starts_with("Use "))
            .collect()
    }

    fn middle(
        name: &str,
        role: Role,
        cx: &mut VisualTestContext,
    ) -> gpui_kit::Point<gpui_kit::Pixels> {
        let node = with_role(role, cx)
            .into_iter()
            .find(|n| n.node.label().is_some_and(|label| label.starts_with(name)))
            .unwrap_or_else(|| panic!("a {role:?} named {name}"));
        let b = node.bounds;
        point(
            b.origin.x + b.size.width / 2.,
            b.origin.y + b.size.height / 2.,
        )
    }

    fn typed(text: &str, cx: &mut VisualTestContext) {
        cx.simulate_input(text);
        frame(cx);
    }

    #[test]
    fn it_starts_in_the_search_pinned_first() {
        let (cx, _) = shown(props(&["gpt-5.2-codex"], &[], &[]));
        typed("codex", cx);
        let search = with_role(Role::SearchInput, cx);
        assert_eq!(search[0].node.value(), Some("codex"));
        assert_eq!(uses(cx), ["Use GPT-5.2 Codex"]);
        let (cx, _) = shown(props(&["gpt-5.2-codex"], &[], &[]));
        assert_eq!(uses(cx)[0], "Use GPT-5.2 Codex");
    }

    /// The first key after what opens it: the window draws it, and gives the key out at once, to its search.
    #[test]
    fn a_key_typed_in_the_frame_it_opens_is_its_searchs() {
        let mut app = app();
        let opened = Rc::new(std::cell::Cell::new(false));
        let cx = open(&mut app, {
            let opened = opened.clone();
            move |_, _| match opened.get() {
                true => ModelBrowser::new("browser", props(&[], &[], &[])).into_any_element(),
                false => gpui_kit::div().into_any_element(),
            }
        });
        opened.set(true);
        cx.update(|window, cx| {
            window.refresh();
            let key = gpui_kit::Keystroke::parse("k").expect("a key");
            window.dispatch_keystroke(key, cx);
        });
        frame(cx);
        let search = with_role(Role::SearchInput, cx);
        assert_eq!(search[0].node.value(), Some("k"));
    }

    #[test]
    fn it_searches_names_ids_and_runtime_names_and_enter_uses_the_first() {
        let (cx, _) = shown(props(&[], &[], &[]));
        typed("openrouter", cx);
        assert_eq!(uses(cx), ["Use Kimi K2"]);
        let (cx, calls) = shown(props(&[], &[], &[]));
        typed("haiku", cx);
        keys("enter", cx);
        assert_eq!(*calls.borrow(), ["pick claude-haiku-4-5"]);
    }

    #[test]
    fn it_lists_the_usable_first_pinned_first_and_the_switched_off_last() {
        let (cx, calls) = shown(props(
            &["gpt-5.2-codex", "kimi-k2"],
            &["gpt-5.2-codex", "claude-opus-5"],
            &[],
        ));
        assert_eq!(
            uses(cx),
            [
                "Use Kimi K2",
                "Use Claude Haiku 4.5",
                "Use Qwen3 Coder 30B",
                "Use some-new-model",
                "Use GPT-5.2 Codex",
                "Use Claude Opus 5, in use",
            ]
        );
        // The first usable model leads, so Enter from the search still picks it.
        keys("enter", cx);
        assert_eq!(*calls.borrow(), ["pick kimi-k2"]);
    }

    #[test]
    fn it_filters_by_pins_and_by_runtime() {
        let (cx, _) = shown(props(&["gpt-5.2-codex"], &[], &[]));
        let at = middle("Pinned", Role::RadioButton, cx);
        crate::harness::click(at, cx);
        assert_eq!(uses(cx).len(), 1);
        let at = middle("Ollama", Role::RadioButton, cx);
        crate::harness::click(at, cx);
        assert_eq!(uses(cx), ["Use Qwen3 Coder 30B", "Use some-new-model"]);
        let radio = with_role(Role::RadioButton, cx)
            .into_iter()
            .find(|n| n.node.label().is_some_and(|l| l.starts_with("Ollama")))
            .unwrap();
        assert_eq!(
            radio.node.toggled(),
            Some(gpui_kit::accesskit::Toggled::True)
        );
        let at = middle("All", Role::RadioButton, cx);
        crate::harness::click(at, cx);
        assert!(uses(cx).len() > 3);
    }

    /// An arrow brings the model it goes to into sight, however long the list.
    #[test]
    fn the_arrows_keep_the_lit_model_in_sight() {
        let mut long = props(&[], &[], &[]);
        let first = long.models[0].clone();
        long.models = (0..60)
            .map(|at| ModelInfo {
                id: format!("model-{at}").into(),
                name: format!("Model {at}").into(),
                ..first.clone()
            })
            .collect();
        let (cx, _) = shown(long);
        for _ in 0..40 {
            keys("down", cx);
            frame(cx);
        }
        let name = SharedString::from("Use Model 39");
        let lit = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| node.node.label() == Some(name.as_ref()))
            .expect("the lit model");
        let list = with_role(Role::Dialog, cx).remove(0).bounds;
        assert!(
            lit.bounds.top() >= list.top() && lit.bounds.bottom() <= list.bottom(),
            "{:?} in {list:?}",
            lit.bounds
        );
    }

    #[test]
    fn the_arrows_move_into_the_list_and_back_and_the_pin_key_pins_the_row() {
        let (cx, calls) = shown(props(&["gpt-5.2-codex"], &[], &[]));
        keys("down", cx);
        keys("down", cx);
        keys("up", cx);
        keys("ctrl-p", cx);
        assert_eq!(*calls.borrow(), ["pin gpt-5.2-codex"]);
        // Without the modifier it is a letter, typed where focus is: nowhere that takes it.
        keys("p", cx);
        assert_eq!(calls.borrow().len(), 1);
        keys("up", cx);
        typed("k", cx);
        assert_eq!(with_role(Role::SearchInput, cx)[0].node.value(), Some("k"));
        // Enter anywhere but the search is the focused button's own: the browser takes none of it.
        keys("down", cx);
        keys("enter", cx);
        assert_eq!(
            calls
                .borrow()
                .iter()
                .filter(|c| c.starts_with("pick"))
                .count(),
            1
        );
    }

    #[test]
    fn it_picks_pins_connects_and_closes() {
        let (cx, calls) = shown(props(&[], &[], &[]));
        let at = middle("Use Kimi K2", Role::Button, cx);
        crate::harness::click(at, cx);
        let at = middle("Pin Kimi K2", Role::Button, cx);
        crate::harness::click(at, cx);
        let at = middle("Connect", Role::Button, cx);
        crate::harness::click(at, cx);
        keys("escape", cx);
        assert_eq!(
            *calls.borrow(),
            ["pick kimi-k2", "pin kimi-k2", "connect", "close"]
        );
    }

    /// Opened from a dialog, it is over it: what is typed is its search's, and Escape and its scrim close it alone.
    #[test]
    fn over_a_dialog_it_has_the_keys_and_the_presses() {
        let app = Box::leak(Box::new(app()));
        let calls = Calls::default();
        let draw = calls.clone();
        let cx = open(app, move |_, _| {
            let under = draw.clone();
            althar_kit::primitives::Dialog::new("team", "Team", move |_, _| {
                under.borrow_mut().push("close the dialog".into());
            })
            .child(browser(props(&[], &[], &["claude-code"]), &draw))
            .into_any_element()
        });
        for _ in 0..3 {
            frame(cx);
        }
        typed("haiku", cx);
        assert_eq!(with_role(Role::ListItem, cx).len(), 1);
        keys("escape", cx);
        crate::harness::click(point(gpui_kit::px(4.), gpui_kit::px(4.)), cx);
        assert_eq!(*calls.borrow(), ["close", "close"]);
    }

    #[test]
    fn it_shows_a_model_of_an_unknown_runtime_by_its_id_and_an_empty_search_as_none() {
        let (cx, _) = shown(props(&[], &[], &["claude-code", "codex", "openrouter"]));
        typed("some-new", cx);
        let row = with_role(Role::ListItem, cx).remove(0);
        assert!(words_of(&row, cx).contains("ollama"));
        for _ in 0.."some-new".len() {
            keys("backspace", cx);
        }
        typed("nothing like this", cx);
        assert!(with_role(Role::ListItem, cx).is_empty());
        keys("enter", cx);
    }

    #[test]
    fn it_says_nothing_beside_a_name_but_where_the_agent_is_off() {
        let (cx, _) = shown(props(&[], &["kimi-k2"], &[]));
        let painted = crate::harness::lines(cx).join("\n");
        for word in ["no reading", "not used", "signed in"] {
            assert!(!painted.contains(word), "{word}");
        }
        let current: Vec<_> = with_role(Role::Button, cx)
            .into_iter()
            .filter(|n| n.node.label() == Some("Use Claude Opus 5, in use"))
            .collect();
        assert_eq!(current.len(), 1);
        assert_eq!(
            current[0].node.aria_current(),
            Some(gpui_kit::accesskit::AriaCurrent::True)
        );

        let mut signed_out = props(&[], &[], &[]);
        signed_out.runtimes[1].how = Some("signed out".into());
        let (cx, _) = shown(signed_out);
        assert!(crate::harness::lines(cx).iter().any(|l| l == "signed out"));
        assert!(!crate::harness::lines(cx).iter().any(|l| l == "Usage"));
    }

    #[test]
    fn it_leaves_out_the_context_column_where_no_model_shown_has_a_window() {
        let (cx, _) = shown(props(&[], &[], &[]));
        assert!(crate::harness::lines(cx).iter().any(|l| l == "Context"));
        typed("some-new-model", cx);
        assert!(!crate::harness::lines(cx).iter().any(|l| l == "Context"));
    }

    fn tips(cx: &mut VisualTestContext) -> Vec<String> {
        with_role(Role::Tooltip, cx)
            .iter()
            .map(|node| node.node.label().unwrap_or_default().to_string())
            .collect()
    }

    /// A name too long for its cell: the web's tests say every name is cut (`scrollWidth` over `clientWidth`);
    /// here the row is laid out, and cuts what has no room.
    const LONG: &str = ", the one that answers before the question has been asked whole";

    fn long_named(ids: &[&str], blocked: &[&str]) -> ModelBrowserProps {
        let mut props = props(&[], blocked, &[]);
        for model in &mut props.models {
            if ids.contains(&model.id.as_ref()) {
                model.name = format!("{}{LONG}", model.name).into();
            }
        }
        props
    }

    fn point_at(name: &str, cx: &mut VisualTestContext) {
        let at = middle(name, Role::Button, cx);
        cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
        crate::harness::after(Duration::from_millis(800), cx);
    }

    #[test]
    fn it_says_a_cut_name_in_full_on_focus_and_on_hover() {
        let (cx, _) = shown(long_named(&["claude-haiku-4-5", "claude-opus-5"], &[]));
        // The arrows move focus into the list, onto the second row's button.
        keys("down down", cx);
        // The first row's tip, opened as focus passed over it, shuts as the second's opens.
        crate::harness::after(Duration::from_millis(400), cx);
        assert_eq!(tips(cx), [format!("Claude Haiku 4.5{LONG}")]);
        keys("escape", cx);
        point_at("Use Claude Opus 5", cx);
        assert_eq!(tips(cx), [format!("Claude Opus 5{LONG}")]);
    }

    #[test]
    fn it_says_a_cut_name_in_full_on_a_switched_off_row_too() {
        let (cx, _) = shown(long_named(&["claude-haiku-4-5"], &["claude-haiku-4-5"]));
        point_at("Use Claude Haiku 4.5", cx);
        assert_eq!(tips(cx), [format!("Claude Haiku 4.5{LONG}")]);
    }

    #[test]
    fn it_says_nothing_more_where_the_name_is_whole() {
        let (cx, _) = shown(props(&[], &[], &[]));
        keys("down down", cx);
        crate::harness::after(Duration::from_millis(400), cx);
        assert!(tips(cx).is_empty());
        point_at("Use Claude Opus 5", cx);
        assert!(tips(cx).is_empty());
    }
}
