//! `primitives/Menu`: a menu a button opens, a short list of commands or of choices, one of which may be current (Radix's
//! `DropdownMenu`, not modal).
//!
//! What opens it opens it as the pointer presses it, and with Enter, Space or the down arrow. Opened from the keyboard,
//! its first item is highlighted; opened by the pointer, the menu itself has focus until the pointer or the arrows
//! highlight an item. Highlighting an item is focusing it, as Radix does: the pointer moving over one highlights it,
//! leaving it gives focus back to the menu. The arrows go round the items (the disabled passed over), Home and Page Up
//! go to the first, End and Page Down to the last, and typing goes to the item whose words start so, as Radix's
//! typeahead does (a second later it starts again). Enter, Space or a press picks the highlighted item, which shuts the
//! menu unless it keeps it open; Escape or a press outside shuts it, and focus goes back to what opened it, unless it has
//! been put somewhere since. An item says whether it was picked with ⌘, Ctrl or Shift held ([`MenuPick`]).
//!
//! What an item does, its description, shows under its label, or at the menu's foot while it is highlighted
//! ([`Descriptions::Foot`]); either way it is the item's accessible description. A setting can sit in it too, changed in
//! place: a few choices side by side ([`MenuSegments`]), or a switch ([`MenuSwitchItem`]).

use std::{cell::RefCell, panic::Location, rc::Rc, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    Modifiers, MouseButton, MouseDownEvent, ParentElement, Refineable, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Subscription, Task, Window,
    accesskit, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

/// The Switch's module, whose classes a switch at a row's end takes.
static SWITCH: Module = Module::new("primitives/Switch/Switch.module.css");

use crate::dom::Unsaid;
use crate::primitives::handlers::{Asks, On};
use crate::primitives::reveal::{Reveal, Revealed};
use crate::primitives::tabbing::Tabbing as _;
use crate::slot::SlotHandler;
use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, HasPopup},
    control::{Pointer, eased, edge, focus_handle, shadows},
    css::{El, Module, State, el},
    fonts::Family,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    motion::Pop,
    observe::{Observe, ObservePart as _},
    primitives::{
        Kbd,
        overlay::{
            Align, Anchored, Change, Changer, EscapeKey, Kept, MakeOpener, OnOpenChange, Opening,
            Outside, Placement, Placing, Presses, Trigger, WithOverlay, after_frame, follow,
            give_focus_back, opener,
        },
        provide::{Provide, provided},
    },
    text::{Case, Line, Tracking, Type, Typed},
    theme::colour,
};

/// How long typed letters add up to one search before it starts again.
const TYPEAHEAD: Duration = Duration::from_secs(1);

/// Where items' descriptions show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Descriptions {
    /// Under each label.
    #[default]
    Under,
    /// At the menu's foot, for the item highlighted, so every row is one line.
    Foot,
}

/// What a story's JSON gives a menu, beside its trigger, children and handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MenuProps {
    /// What the menu is for; read when it opens.
    pub label: SharedString,
    /// A quiet line of explanation at the foot: not an item, so the arrows pass over it, and the menu's description.
    pub note: Option<SharedString>,
    pub descriptions: Descriptions,
    pub placement: Placement,
    pub align: Align,
    pub width: Option<f32>,
    pub open: Option<bool>,
    pub default_open: bool,
}

/// How an item was picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct MenuPick {
    /// With ⌘, Ctrl or Shift held, as a link is opened apart: in a window of its own.
    pub apart: bool,
}

fn held_apart(modifiers: &Modifiers) -> bool {
    modifiers.platform || modifiers.control || modifiers.shift
}

/// A menu `trigger` opens: `Menu::new("effort", Button::new(…), "Effort").child(MenuItem::new(…))`.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    trigger: MakeOpener,
    props: MenuProps,
    note_drawn: Option<AnyElement>,
    children: Vec<AnyElement>,
    on_open_change: Option<OnOpenChange>,
    return_focus: Option<Asks>,
    focused: Option<FocusHandle>,
    style: StyleRefinement,
}

impl Menu {
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl Presses,
        label: impl Into<SharedString>,
    ) -> Menu {
        Menu {
            id: id.into(),
            trigger: opener(trigger),
            props: MenuProps {
                label: label.into(),
                ..MenuProps::default()
            },
            note_drawn: None,
            children: Vec::new(),
            on_open_change: None,
            return_focus: None,
            focused: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: MenuProps) -> Menu {
        self.props = props;
        self
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> Menu {
        self.props.note = Some(note.into());
        self
    }

    /// The note drawn as more than plain words (a command in its own type); `note` still says it.
    pub fn note_drawn(mut self, drawn: Option<AnyElement>) -> Menu {
        self.note_drawn = drawn;
        self
    }

    pub fn descriptions(mut self, descriptions: Descriptions) -> Menu {
        self.props.descriptions = descriptions;
        self
    }

    pub fn placement(mut self, placement: Placement) -> Menu {
        self.props.placement = placement;
        self
    }

    pub fn align(mut self, align: Align) -> Menu {
        self.props.align = align;
        self
    }

    pub fn width(mut self, width: f32) -> Menu {
        self.props.width = Some(width);
        self
    }

    pub fn open(mut self, open: bool) -> Menu {
        self.props.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> Menu {
        self.props.default_open = open;
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Menu {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// The trigger is focused through the consumer's handle, as a `ref` lets the web focus it.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Menu {
        self.focused = Some(focus.clone());
        self
    }

    /// Whether shutting gives focus back to what opened it: not where what was picked took it on, such as a field.
    pub fn return_focus(mut self, return_focus: impl Fn(&App) -> bool + 'static) -> Menu {
        self.return_focus = Some(Rc::new(return_focus));
        self
    }
}

impl ParentElement for Menu {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Menu {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An item as the menu goes round them: its focus, its words for typing to, and whether it can be highlighted.
struct Entry {
    focus: FocusHandle,
    text: SharedString,
    disabled: bool,
    description: Option<SharedString>,
}

/// What the menu keeps across frames beyond what every overlay does.
#[derive(Default)]
struct MenuKept {
    /// The letters typed so far, and the timer that forgets them.
    search: String,
    forget: Option<Task<()>>,
    /// What had focus as it shut, for focus to go back to what opened it only if nothing has moved it since.
    restore: Option<Option<FocusHandle>>,
    /// The menu's scroll, which keeps the item a key moved to in sight.
    reveal: Reveal,
    /// Hears the window lose the front, while it is open.
    leaves: Option<Subscription>,
}

/// What a menu gives the parts inside it as it draws them.
struct MenuCx {
    id: ElementId,
    changer: Changer,
    kept: Entity<MenuKept>,
    content: FocusHandle,
    foot: bool,
    /// Going: it takes no pointer, so leaving an item as it goes moves no focus.
    closing: bool,
    entries: RefCell<Vec<Entry>>,
    reveal: Reveal,
}

impl MenuCx {
    /// Takes the next item's place: its index, its id and its focus.
    fn enter(
        &self,
        text: SharedString,
        disabled: bool,
        description: Option<SharedString>,
        window: &mut Window,
        cx: &mut App,
    ) -> (ElementId, FocusHandle) {
        let index = self.entries.borrow().len();
        let id: ElementId = (self.id.clone(), format!("item-{index}")).into();
        let focus = focus_handle(&id, window, cx);
        self.entries.borrow_mut().push(Entry {
            focus: focus.clone(),
            text,
            disabled,
            description,
        });
        (id, focus)
    }

    fn enabled(&self) -> Vec<FocusHandle> {
        self.entries
            .borrow()
            .iter()
            .filter(|entry| !entry.disabled)
            .map(|entry| entry.focus.clone())
            .collect()
    }

    /// Highlights the first item that can be.
    fn highlight_first(&self, window: &mut Window, cx: &mut App) {
        if let Some(first) = self.enabled().first() {
            first.focus(window, cx);
            self.reveal.ask();
        }
    }

    /// The menu's keys, as Radix's content and its roving focus hear them.
    fn key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let key = &event.keystroke;
        let modified = key.modifiers.control || key.modifiers.alt || key.modifiers.platform;
        if !modified
            && let Some(typed) = key
                .key_char
                .as_ref()
                .filter(|typed| typed.chars().count() == 1)
        {
            self.type_ahead(typed, window, cx);
            cx.stop_propagation();
            return;
        }
        if modified {
            return;
        }
        let items = self.enabled();
        if items.is_empty() {
            return;
        }
        let at = items.iter().position(|item| item.is_focused(window));
        let next = match (at, key.key.as_str()) {
            // On the menu itself, only the keys that go to the first or the last item.
            (None, "down" | "pageup" | "home") => Some(0),
            (None, "up" | "pagedown" | "end") => Some(items.len() - 1),
            (Some(at), "down") => Some((at + 1) % items.len()),
            (Some(at), "up") => Some((at + items.len() - 1) % items.len()),
            (Some(_), "home" | "pageup") => Some(0),
            (Some(_), "end" | "pagedown") => Some(items.len() - 1),
            _ => None,
        };
        if let Some(next) = next {
            items[next].focus(window, cx);
            self.reveal.ask();
            cx.stop_propagation();
        }
    }

    /// Radix's typeahead: the letters typed in the last second, and the next item whose words start so.
    fn type_ahead(&self, typed: &str, window: &mut Window, cx: &mut App) {
        let search = format!("{}{typed}", self.kept.read(cx).search);
        let (texts, focuses): (Vec<SharedString>, Vec<FocusHandle>) = self
            .entries
            .borrow()
            .iter()
            .filter(|entry| !entry.disabled)
            .map(|entry| (entry.text.clone(), entry.focus.clone()))
            .unzip();
        let current = focuses.iter().position(|focus| focus.is_focused(window));
        let next = next_match(&texts, &search, current);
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
        if let Some(next) = next {
            focuses[next].focus(window, cx);
            self.reveal.ask();
        }
    }

    /// Whether letters typed are being added up, so Space is one of them rather than a pick.
    fn typing_ahead(&self, cx: &App) -> bool {
        !self.kept.read(cx).search.is_empty()
    }

    /// An item picked: what it does, then the menu shuts, unless the item keeps it open.
    fn pick(&self, keep_open: bool, window: &mut Window, cx: &mut App) {
        if !keep_open {
            self.changer.change(false, window, cx);
        }
    }
}

/// Radix's `getNextMatch`: the next of `texts` after the current one that starts with `search`, ignoring case; a
/// letter typed again and again steps through the items it starts.
pub fn next_match(texts: &[SharedString], search: &str, current: Option<usize>) -> Option<usize> {
    let mut chars = search.chars();
    let first = chars.next()?;
    let repeated = search.chars().count() > 1 && chars.all(|char| char == first);
    let search = match repeated {
        true => first.to_string(),
        false => search.to_string(),
    }
    .to_lowercase();
    let start = current.unwrap_or(0);
    let wrapped = (0..texts.len()).map(|step| (start + step) % texts.len());
    let exclude_current = search.chars().count() == 1;
    let found = wrapped
        .filter(|index| !(exclude_current && Some(*index) == current))
        .find(|index| texts[*index].to_lowercase().starts_with(&search));
    found.filter(|found| Some(*found) != current)
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let kept = Kept::of(&id, props.default_open, window, cx);
        let menu_kept =
            window.use_keyed_state((id.clone(), "menu"), cx, |_, _| MenuKept::default());
        let changer = Changer::new(&kept, props.open, self.on_open_change.clone());
        let shown = changer.shown(cx);
        let trigger_focus = (self.focused)
            .unwrap_or_else(|| focus_handle(&(id.clone(), "trigger").into(), window, cx))
            .tab_stop(true);
        let content = focus_handle(&(id.clone(), "content").into(), window, cx);
        if shown {
            super::overlay::opens(&trigger_focus, &content);
        }

        let on_escape = {
            let changer = changer.clone();
            Rc::new(
                move |_: &mut EscapeKey, window: &mut Window, cx: &mut App| {
                    changer.change(false, window, cx);
                    true
                },
            )
        };
        let change = follow(&kept, shown, on_escape, window, cx);
        let menu = Rc::new(MenuCx {
            id: id.clone(),
            changer: changer.clone(),
            kept: menu_kept.clone(),
            content: content.clone(),
            foot: props.descriptions == Descriptions::Foot,
            closing: !shown,
            entries: RefCell::new(Vec::new()),
            reveal: menu_kept.read(cx).reveal.clone(),
        });
        match change {
            Change::Opened => {
                let leaves = super::overlay::leaves(&menu_kept, &changer, window, cx);
                menu_kept.update(cx, |kept, _| {
                    kept.restore = None;
                    kept.leaves = Some(leaves);
                });
                // The menu takes focus as it opens; opened from the keyboard, its first item.
                let by_keyboard = window.last_input_was_keyboard();
                let menu = menu.clone();
                after_frame(window, cx, move |window, cx| {
                    menu.content.focus(window, cx);
                    if by_keyboard {
                        menu.highlight_first(window, cx);
                    }
                });
            }
            Change::Shut => {
                super::overlay::drop_focus(&content, window, cx);
                // A press outside keeps focus where it went; otherwise it is given back once the menu has gone.
                let restore = (!kept.read(cx).interacted_outside).then(|| window.focused(cx));
                if restore.is_some() {
                    super::overlay::gives_back(&trigger_focus, window);
                }
                kept.update(cx, |kept, _| kept.moved_on = false);
                menu_kept.update(cx, |kept, _| {
                    kept.restore = restore;
                    kept.search.clear();
                    kept.leaves = None;
                });
            }
            Change::Same => {}
        }

        let pop = Pop::sample((id.clone(), "pop"), shown, window, cx);
        if pop.shown
            && let Some(was) = &menu_kept.read(cx).restore
            && let Some(now) = window.focused(cx)
            && Some(&now) != was.as_ref()
        {
            kept.update(cx, |kept, _| kept.moved_on = true);
        }
        if !pop.shown
            && let Some(was) = menu_kept.update(cx, |kept, _| kept.restore.take())
        {
            let last = super::overlay::has_gone(&trigger_focus, window);
            // Gone: focus goes back to its button, unless it was put somewhere since, as into another menu.
            let now = window.focused(cx);
            let since = match now.is_some() {
                true => now != was,
                false => kept.read(cx).moved_on,
            };
            let wanted = self.return_focus.as_ref().is_none_or(|wanted| wanted(cx));
            if last && !since && wanted && kept.read(cx).trigger_tracks {
                let trigger = trigger_focus.clone();
                after_frame(window, cx, move |window, cx| {
                    give_focus_back(&trigger, window, cx);
                });
            }
        }

        let layer = kept.read(cx).layer.clone();
        if let Some(layer) = &layer {
            let (outside_changer, anchor) = (changer.clone(), kept.read(cx).anchor.clone());
            layer.on_outside(Rc::new(move |event: &MouseDownEvent, window, cx| {
                let at = event.position;
                let mut outside = Outside::new(at);
                // Its button opens and shuts it: pressed as the menu goes, it opens it again.
                if anchor.get().is_some_and(|anchor| anchor.contains(&at)) {
                    outside.prevent_default();
                }
                if !outside.default_prevented() {
                    outside_changer
                        .kept
                        .update(cx, |kept, _| kept.interacted_outside = true);
                    outside_changer.change(false, window, cx);
                }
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
        let (trigger, tracks) = (self.trigger)(Opening {
            popup: Some(HasPopup::Menu),
            expanded: Some(shown),
            description: None,
            focus: trigger_focus.clone(),
        });
        kept.update(cx, |kept, _| kept.trigger_tracks = tracks);
        let trigger = Trigger::new(trigger, anchor.clone())
            .kept(hovered, pressed)
            .on_press({
                let changer = changer.clone();
                move |event, window, cx| {
                    if !event.modifiers.control {
                        let next = !changer.shown(cx);
                        changer.change(next, window, cx);
                        // The focus isn't the button's until the menu gives it back, showing it as what had it did.
                        if next {
                            window.prevent_default();
                        }
                    }
                }
            })
            .on_key_down({
                let changer = changer.clone();
                move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.modified() {
                        return;
                    }
                    match key.key.as_str() {
                        "enter" | "space" => {
                            let next = !changer.shown(cx);
                            changer.change(next, window, cx);
                        }
                        "down" => changer.change(true, window, cx),
                        _ => return,
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });

        let panel = pop.shown.then(|| {
            let theme = super::retheme::page(cx);
            let viewport = window.viewport_size();
            let available = placed.get().map(|placed| placed.available);
            let max_width =
                (viewport.width - px(16.)).min(available.map_or(viewport.width, |a| a.width));
            let mut content_div = div()
                .id((id.clone(), "content"))
                .role(Role::Menu)
                .aria_label(props.label.clone())
                .when_some(props.note.clone(), |menu, note| menu.aria_description(note))
                // Going, it takes no pointer (`inert` below): nor its focus from a press through it.
                .when(shown, |menu| menu.track_focus(&content))
                .track_scroll(menu.reveal.scroll())
                .root_type(cx.theme())
                .flex()
                .flex_col()
                .min_w(px(200.))
                .max_w(max_width)
                .when_some(available, |menu, available| menu.max_h(available.height))
                .overflow_y_scroll()
                .p(px(5.))
                .bg(colour(theme.paper))
                .border_1()
                .border_color(colour(theme.line_2))
                .rounded(px(tokens::R_LG))
                .shadow(shadows(theme.lift_pop))
                .opacity(pop.opacity)
                .when_some(props.width, |menu, width| menu.w(px(width)))
                // Nor a key: one pressed as it goes is the page's, though an item of it has focus still.
                .when(shown, |content| {
                    let menu = menu.clone();
                    content.on_key_down(move |event: &KeyDownEvent, window, cx| {
                        menu.key(event, window, cx)
                    })
                })
                // Tab stays, as Radix's menu content prevents it.
                .on_tab(|_, _, _| {}, cx)
                .children(self.children)
                .when(menu.foot, |content| content.child(Said))
                .when_some(props.note.clone(), |content, note| {
                    let drawn = self.note_drawn.unwrap_or_else(|| note.into_any_element());
                    content.child(
                        div()
                            .mt(px(4.))
                            .mx(px(-5.))
                            .px(px(13.))
                            .pt(px(8.))
                            .pb(px(4.))
                            .border_t_1()
                            .border_color(colour(theme.line))
                            .text_size(px(11.))
                            .line_height(Line::Times(1.45))
                            .text_color(colour(theme.t_3))
                            .child(drawn),
                    )
                });
            content_div.style().refine(&self.style);
            Anchored::new(anchor, Placing::new(props.placement, props.align), {
                // `.menu`, as the web's motion capture names it once it has gone.
                crate::observe::say(crate::observe::Said {
                    part: Some("menu"),
                    ..Default::default()
                });
                Provide::new(menu.clone(), content_div.observe())
            })
            .pop(&pop)
            .placed(placed)
            .layer(layer)
            .inert(!shown)
            .into_any_element()
        });

        WithOverlay::new(id.clone(), trigger, panel, tokens::Z_POPOVER)
    }
}

/// The highlighted item's description, at the foot of a menu of one-line rows: drawn after the items, which say it. Not
/// as the menu goes, when it is gone from the page's at once.
#[derive(IntoElement)]
struct Said;

impl RenderOnce for Said {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let Some(menu) = provided::<MenuCx>() else {
            return div().into_any_element();
        };
        let said = menu
            .entries
            .borrow()
            .iter()
            .find(|entry| !menu.closing && entry.focus.is_focused(window))
            .and_then(|entry| entry.description.clone());
        match said {
            None => div().into_any_element(),
            // Read out as each item's own description, so what it says in sight is hidden from what reads.
            Some(said) => El::new()
                .tag("div")
                .attr("aria-hidden", "true")
                .style("margin", "4px -5px 0")
                .style("padding", "7px 13px 5px")
                .style("border-top", "1px solid var(--line)")
                .style("font-size", "11px")
                .style("line-height", "1.45")
                .style("color", "var(--t-3)")
                .text(said)
                .into_any_element(),
        }
    }
}

// ---- Items ----

/// What every kind of item has.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemProps {
    /// Quieter text after the label: a count, a short note.
    pub hint: Option<SharedString>,
    /// A second line under the label, or at the menu's foot: read as the item's description.
    pub description: Option<SharedString>,
    pub kbd: Option<SharedString>,
    pub disabled: bool,
    /// Picking it leaves the menu open, for choices you may change twice.
    pub keep_open: bool,
}

/// An item's tone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuTone {
    #[default]
    Default,
    /// It ends or throws away something.
    Danger,
}

/// What kind of item a row is, and what picking it does.
enum ItemKind {
    Command {
        on_select: Option<On<MenuPick>>,
    },
    Radio {
        value: SharedString,
    },
    Checkbox {
        checked: bool,
        on_checked_change: Option<On<bool>>,
    },
}

/// The look of a row, worked out once for every kind.
struct Row {
    label: AnyElement,
    label_text: SharedString,
    props: ItemProps,
    lead: Option<AnyElement>,
    /// Drawn in place of the hint's words, which it is still described by.
    hint: Option<AnyElement>,
    /// Drawn in place of the description's words, likewise.
    said: Option<AnyElement>,
    tone: MenuTone,
    quiet: bool,
    kind: ItemKind,
}

/// The described words a screen reader hears after the name: the description, then the hint.
fn described(props: &ItemProps) -> Option<SharedString> {
    let parts: Vec<&str> = [props.description.as_deref(), props.hint.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" ").into())
}

/// A command in a menu: `MenuItem::new("Copy link").on_select(|pick, window, cx| …)`.
#[derive(IntoElement)]
pub struct MenuItem {
    label: SharedString,
    /// Drawn in place of the label, which stays its name.
    content: Option<AnyElement>,
    props: ItemProps,
    icon: Option<IconName>,
    lead: Option<AnyElement>,
    hint: Option<AnyElement>,
    said: Option<AnyElement>,
    tone: MenuTone,
    quiet: bool,
    on_select: Option<On<MenuPick>>,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>) -> MenuItem {
        MenuItem {
            label: label.into(),
            content: None,
            props: ItemProps::default(),
            icon: None,
            lead: None,
            hint: None,
            said: None,
            tone: MenuTone::Default,
            quiet: false,
            on_select: None,
        }
    }

    /// What it shows in place of its label, which stays its name: a model with its mark.
    pub fn content(mut self, content: impl IntoElement) -> MenuItem {
        self.content = Some(content.into_any_element());
        self
    }

    pub fn props(mut self, props: ItemProps) -> MenuItem {
        self.props = props;
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> MenuItem {
        self.props.hint = Some(hint.into());
        self
    }

    /// A hint drawn as `drawn`, and read out as `said`: a dot and a number.
    pub fn hint_as(mut self, drawn: impl IntoElement, said: impl Into<SharedString>) -> MenuItem {
        self.hint = Some(drawn.into_any_element());
        self.hint(said)
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> MenuItem {
        self.props.description = Some(description.into());
        self
    }

    /// A description drawn as `drawn`, and read out as `said`: an address, in its own type.
    pub fn description_as(
        mut self,
        drawn: impl IntoElement,
        said: impl Into<SharedString>,
    ) -> MenuItem {
        self.said = Some(drawn.into_any_element());
        self.description(said)
    }

    pub fn kbd(mut self, kbd: impl Into<SharedString>) -> MenuItem {
        self.props.kbd = Some(kbd.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> MenuItem {
        self.props.disabled = disabled;
        self
    }

    pub fn keep_open(mut self, keep_open: bool) -> MenuItem {
        self.props.keep_open = keep_open;
        self
    }

    pub fn icon(mut self, icon: IconName) -> MenuItem {
        self.icon = Some(icon);
        self
    }

    /// Something before the label in place of an icon, like a project's mark.
    pub fn lead(mut self, lead: impl IntoElement) -> MenuItem {
        self.lead = Some(lead.into_any_element());
        self
    }

    pub fn tone(mut self, tone: MenuTone) -> MenuItem {
        self.tone = tone;
        self
    }

    /// With danger: grey like the items round it until it is highlighted, then red.
    pub fn quiet(mut self, quiet: bool) -> MenuItem {
        self.quiet = quiet;
        self
    }

    pub fn on_select(mut self, on: impl Fn(MenuPick, &mut Window, &mut App) + 'static) -> MenuItem {
        self.on_select = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lead = self.lead.or_else(|| {
            self.icon
                .map(|icon| Icon::new(icon).size(13.).into_any_element())
        });
        row(
            Row {
                label: self
                    .content
                    .unwrap_or_else(|| self.label.clone().into_any_element()),
                label_text: self.label,
                props: self.props,
                lead,
                hint: self.hint,
                said: self.said,
                tone: self.tone,
                quiet: self.quiet,
                kind: ItemKind::Command {
                    on_select: self.on_select,
                },
            },
            window,
            cx,
        )
    }
}

/// What a radio group gives its choices.
struct RadioCx {
    value: SharedString,
    on_change: Option<On<SharedString>>,
}

/// A set of choices where one is current, under a small heading that is also its name.
#[derive(IntoElement)]
pub struct MenuRadioGroup {
    label: SharedString,
    value: SharedString,
    on_change: Option<On<SharedString>>,
    children: Vec<AnyElement>,
}

impl MenuRadioGroup {
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> MenuRadioGroup {
        MenuRadioGroup {
            label: label.into(),
            value: value.into(),
            on_change: None,
            children: Vec::new(),
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> MenuRadioGroup {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl ParentElement for MenuRadioGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for MenuRadioGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let radio = Rc::new(RadioCx {
            value: self.value,
            on_change: self.on_change,
        });
        group(
            self.label,
            Provide::new(radio, div().flex().flex_col().children(self.children)),
            cx,
        )
    }
}

/// One choice in a [`MenuRadioGroup`]; the current one carries a check.
#[derive(IntoElement)]
pub struct MenuRadioItem {
    value: SharedString,
    label: SharedString,
    content: Option<AnyElement>,
    props: ItemProps,
    lead: Option<AnyElement>,
}

impl MenuRadioItem {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> MenuRadioItem {
        MenuRadioItem {
            value: value.into(),
            label: label.into(),
            content: None,
            props: ItemProps::default(),
            lead: None,
        }
    }

    /// What it shows in place of its label, which stays its name: a folder as code.
    pub fn content(mut self, content: impl IntoElement) -> MenuRadioItem {
        self.content = Some(content.into_any_element());
        self
    }

    pub fn props(mut self, props: ItemProps) -> MenuRadioItem {
        self.props = props;
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> MenuRadioItem {
        self.props.hint = Some(hint.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> MenuRadioItem {
        self.props.description = Some(description.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> MenuRadioItem {
        self.props.disabled = disabled;
        self
    }

    pub fn keep_open(mut self, keep_open: bool) -> MenuRadioItem {
        self.props.keep_open = keep_open;
        self
    }

    /// Something before the label, like a lab's mark.
    pub fn lead(mut self, lead: impl IntoElement) -> MenuRadioItem {
        self.lead = Some(lead.into_any_element());
        self
    }
}

impl RenderOnce for MenuRadioItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        row(
            Row {
                label: self
                    .content
                    .unwrap_or_else(|| self.label.clone().into_any_element()),
                label_text: self.label,
                props: self.props,
                lead: self.lead,
                hint: None,
                said: None,
                tone: MenuTone::Default,
                quiet: false,
                kind: ItemKind::Radio { value: self.value },
            },
            window,
            cx,
        )
    }
}

/// A choice that is on or off by itself, among others that may be on too; it carries a check while on.
#[derive(IntoElement)]
pub struct MenuCheckboxItem {
    label: SharedString,
    checked: bool,
    props: ItemProps,
    on_checked_change: Option<On<bool>>,
}

impl MenuCheckboxItem {
    pub fn new(label: impl Into<SharedString>, checked: bool) -> MenuCheckboxItem {
        MenuCheckboxItem {
            label: label.into(),
            checked,
            props: ItemProps::default(),
            on_checked_change: None,
        }
    }

    pub fn props(mut self, props: ItemProps) -> MenuCheckboxItem {
        self.props = props;
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> MenuCheckboxItem {
        self.props.description = Some(description.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> MenuCheckboxItem {
        self.props.hint = Some(hint.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> MenuCheckboxItem {
        self.props.disabled = disabled;
        self
    }

    pub fn keep_open(mut self, keep_open: bool) -> MenuCheckboxItem {
        self.props.keep_open = keep_open;
        self
    }

    pub fn on_checked_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> MenuCheckboxItem {
        self.on_checked_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for MenuCheckboxItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        row(
            Row {
                label: self.label.clone().into_any_element(),
                label_text: self.label,
                props: self.props,
                lead: None,
                hint: None,
                said: None,
                tone: MenuTone::Default,
                quiet: false,
                kind: ItemKind::Checkbox {
                    checked: self.checked,
                    on_checked_change: self.on_checked_change,
                },
            },
            window,
            cx,
        )
    }
}

/// What picking a row does, by its kind, with the pick it was.
fn picked(
    kind: &ItemKind,
    radio: Option<&RadioCx>,
    pick: MenuPick,
    window: &mut Window,
    cx: &mut App,
) {
    match kind {
        ItemKind::Command { on_select } => {
            if let Some(on) = on_select {
                on(pick, window, cx);
            }
        }
        // Told only of a change, as Radix's radio group tells it.
        ItemKind::Radio { value } => {
            if let Some(on) = radio
                .filter(|radio| radio.value != *value)
                .and_then(|radio| radio.on_change.clone())
            {
                on(value.clone(), window, cx);
            }
        }
        ItemKind::Checkbox {
            checked,
            on_checked_change,
        } => {
            if let Some(on) = on_checked_change {
                on(!checked, window, cx);
            }
        }
    }
}

/// Draws a row of any kind: `.item` and its parts.
fn row(row: Row, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(menu) = provided::<MenuCx>() else {
        return row.label;
    };
    let radio = provided::<RadioCx>();
    let theme = cx.theme().tokens;
    let props = row.props.clone();
    let foot = menu.foot;
    let tall = props.description.is_some() && !foot;
    let (id, focus) = menu.enter(
        row.label_text.clone(),
        props.disabled,
        props.description.clone(),
        window,
        cx,
    );
    let checked = match &row.kind {
        ItemKind::Radio { value } => {
            Some(radio.as_ref().is_some_and(|radio| radio.value == *value))
        }
        ItemKind::Checkbox { checked, .. } => Some(*checked),
        ItemKind::Command { .. } => None,
    };
    let forced = forced::take(Kind::new("div").role(match checked {
        None => "menuitem",
        Some(_) if matches!(row.kind, ItemKind::Radio { .. }) => "menuitemradio",
        Some(_) => "menuitemcheckbox",
    }));
    let pointer = Pointer::read(&id, &focus, forced, window, cx);
    let highlighted = focus.is_focused(window) || forced.focus;
    let disabled = props.disabled;
    let ink = match (disabled, row.tone, row.quiet, highlighted) {
        (true, _, _, _) => theme.t_4,
        (false, MenuTone::Danger, false, _) | (false, MenuTone::Danger, true, true) => theme.danger,
        (false, MenuTone::Danger, true, false) => theme.t_2,
        (false, MenuTone::Default, _, _) => theme.t_1,
    };
    let background = match (pointer.held && !disabled, highlighted || pointer.hovered) {
        (true, _) => Some(theme.pressed_paper),
        (false, true) => Some(theme.hover_paper),
        (false, false) => None,
    };
    let lead_ink = match (disabled, row.tone) {
        (true, _) => theme.t_4,
        (false, MenuTone::Danger) if !row.quiet || highlighted => theme.danger,
        _ => theme.t_3,
    };

    let kind = Rc::new(row.kind);
    let keep_open = props.keep_open;
    let label = div()
        .flex_1()
        .min_w(px(0.))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(row.label);
    let parts = match (props.description.clone(), tall) {
        (Some(description), true) => div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(label.flex_none())
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(gpui_kit::FontWeight::NORMAL)
                    .line_height(Line::Times(1.4))
                    .text_color(colour(theme.t_3))
                    .child((row.said).unwrap_or_else(|| description.into_any_element())),
            )
            .into_any_element(),
        _ => label.into_any_element(),
    };

    let mut item = div()
        .id(id.clone())
        .role(match &*kind {
            ItemKind::Command { .. } => Role::MenuItem,
            ItemKind::Radio { .. } => Role::MenuItemRadio,
            ItemKind::Checkbox { .. } => Role::MenuItemCheckBox,
        })
        .aria_label(row.label_text.clone())
        .when_some(described(&props), |item, described| {
            item.aria_description(described)
        })
        .when_some(checked, |item, checked| {
            item.aria_toggled(match checked {
                true => accesskit::Toggled::True,
                false => accesskit::Toggled::False,
            })
        })
        .track_focus(&focus)
        .relative()
        .flex()
        .gap(px(8.))
        .px(px(9.))
        .rounded(px(6.))
        .text_size(px(12.5))
        .text_color(colour(ink))
        .when(checked == Some(true), |item| {
            item.font_weight(gpui_kit::FontWeight(550.))
        })
        .map(|item| match tall {
            true => item.min_h(px(30.)).py(px(7.)).items_start(),
            false => item.h(px(30.)).items_center(),
        })
        .when_some(background, |item, background| item.bg(colour(background)))
        .when(pointer.focus_visible && highlighted, |item| {
            item.shadow(vec![edge(1.5, colour(theme.signal))])
        })
        .when_some(row.lead, |item, lead| {
            item.child(
                div()
                    .flex()
                    .flex_none()
                    .when(tall, |lead| lead.mt(px(2.)))
                    .text_color(colour(lead_ink))
                    .child(lead),
            )
        })
        .child(parts)
        .when_some(props.hint.clone(), |item, hint| {
            let hint = row.hint.unwrap_or_else(|| hint.into_any_element());
            item.child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .font_weight(gpui_kit::FontWeight::NORMAL)
                    // `.hint`'s `font-variant-numeric: tabular-nums`: a count's digits are each as wide.
                    .font_features(crate::fonts::features(true, true))
                    .text_color(colour(if disabled { theme.t_4 } else { theme.t_3 }))
                    .child(hint),
            )
        })
        .when_some(props.kbd.clone(), |item, kbd| {
            // A letter alone is in most names, and what is in the name isn't read again: the key says itself.
            let unread = (row.label_text.to_lowercase()).contains(&kbd.to_lowercase());
            item.child(Kbd::new(kbd.clone())).when(unread, |item| {
                item.child(
                    div()
                        .id("key")
                        .absolute()
                        .size_0()
                        .role(Role::Label)
                        .aria_value(kbd),
                )
            })
        })
        .when(checked.is_some(), |item| {
            item.child(
                div()
                    .flex()
                    .flex_none()
                    .w(px(12.))
                    .when(tall, |check| check.mt(px(2.)))
                    .text_color(colour(if disabled { theme.t_4 } else { theme.t_1 }))
                    .when(checked == Some(true), |check| {
                        // The web's `.check` is a line of the item's text, the drawing on its baseline: a pixel down
                        // a line 1.45 times as tall as the words.
                        check.child(
                            div()
                                .h(px(18.125))
                                .pt(px(1.))
                                .child(Icon::new(IconName::Check).size(12.)),
                        )
                    }),
            )
        });
    if !menu.closing {
        let (moving, leaving) = (menu.clone(), menu.clone());
        let focus_move = focus.clone();
        // Heard with the pointer's own following.
        let left: SlotHandler<bool> = Rc::new({
            let focus = focus.clone();
            move |hovered: &bool, window: &mut Window, cx: &mut App| {
                if !*hovered && focus.is_focused(window) {
                    leaving.content.focus(window, cx);
                }
            }
        });
        item = Pointer::track_hearing(&id, item, Some(left), window, cx);
        item = item
            // The pointer moving over an item highlights it; over a disabled one, the menu itself.
            .on_mouse_move(move |_, window, cx| match disabled {
                false if !focus_move.is_focused(window) => focus_move.focus(window, cx),
                true if !moving.content.is_focused(window) => moving.content.focus(window, cx),
                _ => {}
            });
        if !disabled {
            let (menu_up, kind_up, radio_up) = (menu.clone(), kind.clone(), radio.clone());
            let (menu_key, kind_key, radio_key) = (menu.clone(), kind.clone(), radio.clone());
            item = item
                .on_mouse_up(MouseButton::Left, move |event, window, cx| {
                    let pick = MenuPick {
                        apart: held_apart(&event.modifiers),
                    };
                    picked(&kind_up, radio_up.as_deref(), pick, window, cx);
                    menu_up.pick(keep_open, window, cx);
                    cx.stop_propagation();
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    let space = key.key == "space";
                    if !(key.key == "enter" || space) || (space && menu_key.typing_ahead(cx)) {
                        return;
                    }
                    let pick = MenuPick {
                        apart: held_apart(&key.modifiers),
                    };
                    picked(&kind_key, radio_key.as_deref(), pick, window, cx);
                    menu_key.pick(keep_open, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                });
        }
    }
    let item = item
        .aria(Aria {
            disabled,
            ..Aria::default()
        })
        .observe();
    Revealed::new(item, focus.is_focused(window), &menu.reveal).into_any_element()
}

/// The small heading over a group: `font: 500 10.5px/1 var(--mono)`, spaced and in capitals.
fn heading(label: &SharedString, cx: &App) -> impl IntoElement {
    let theme = cx.theme().tokens;
    div()
        .px(px(9.))
        .pt(px(7.))
        .pb(px(6.))
        .type_style(Type::new(500., 10.5, Line::Times(1.), Family::Mono))
        .tracking(Tracking::Em(0.06))
        .text_color(colour(theme.t_3))
        .child(Case::Upper.of(label))
}

/// A group of items under its heading, named by it.
fn group(label: SharedString, children: impl IntoElement, cx: &App) -> AnyElement {
    let id: ElementId = (ElementId::from("menu-group"), label.clone()).into();
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(label.clone())
        .flex()
        .flex_col()
        .child(Unsaid::new(heading(&label, cx)))
        .child(children)
        .observe()
        .into_any_element()
}

/// Items that belong together, under a small heading.
#[derive(IntoElement)]
pub struct MenuGroup {
    label: SharedString,
    children: Vec<AnyElement>,
}

impl MenuGroup {
    pub fn new(label: impl Into<SharedString>) -> MenuGroup {
        MenuGroup {
            label: label.into(),
            children: Vec::new(),
        }
    }
}

impl ParentElement for MenuGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for MenuGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        group(
            self.label,
            div().flex().flex_col().children(self.children),
            cx,
        )
    }
}

/// A hairline between items, out to the menu's edges.
#[derive(IntoElement)]
pub struct MenuSeparator {
    /// Where it was made, and which of those made there it is: what it is known by.
    at: &'static Location<'static>,
    nth: usize,
}

impl MenuSeparator {
    #[track_caller]
    pub fn new() -> MenuSeparator {
        MenuSeparator {
            at: Location::caller(),
            nth: 0,
        }
    }

    /// One of those a loop makes: each in a menu is told apart by its number.
    pub fn nth(mut self, nth: usize) -> MenuSeparator {
        self.nth = nth;
        self
    }
}

impl Default for MenuSeparator {
    #[track_caller]
    fn default() -> MenuSeparator {
        MenuSeparator::new()
    }
}

impl RenderOnce for MenuSeparator {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let MenuSeparator { at, nth } = self;
        div()
            .id(ElementId::Name(
                format!(
                    "separator {}:{}:{} {nth}",
                    at.file(),
                    at.line(),
                    at.column()
                )
                .into(),
            ))
            .role(Role::Splitter)
            .h(px(1.))
            .my(px(4.))
            .mx(px(-5.))
            // Taller than its room, a menu has no more to take back than its lines, as on the web.
            .flex_shrink_1()
            .min_h_0()
            .bg(colour(cx.theme().tokens.line))
            .observe()
    }
}

// ---- Settings changed in place ----

/// One of a setting's choices.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuSegment {
    pub value: SharedString,
    pub label: SharedString,
    /// What choosing it means: said as the menu says its items' descriptions.
    #[serde(default)]
    pub description: Option<SharedString>,
}

/// A setting's few choices side by side, as Segmented draws them, changed in place: each is a menu item the arrows
/// reach as any other, and choosing one keeps the menu open.
#[derive(IntoElement)]
pub struct MenuSegments {
    label: SharedString,
    value: SharedString,
    options: Vec<MenuSegment>,
    on_change: Option<On<SharedString>>,
}

impl MenuSegments {
    pub fn new(
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        options: Vec<MenuSegment>,
    ) -> MenuSegments {
        MenuSegments {
            label: label.into(),
            value: value.into(),
            options,
            on_change: None,
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> MenuSegments {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for MenuSegments {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let Some(menu) = provided::<MenuCx>() else {
            return div().into_any_element();
        };
        let group_id: ElementId = (menu.id.clone(), format!("segments-{}", self.label)).into();
        let options = self.options.into_iter().map(|option| {
            let (id, focus) = menu.enter(
                option.label.clone(),
                false,
                option.description.clone(),
                window,
                cx,
            );
            let checked = option.value == self.value;
            let forced = forced::take(Kind::new("div").role("menuitemradio"));
            let pointer = Pointer::read(&id, &focus, forced, window, cx);
            let highlighted = focus.is_focused(window) || forced.focus;
            // The one on has no ground of its own: the web's menu draws no indicator behind its choices.
            let (ground, ink) = match (checked, highlighted || pointer.hovered || pointer.held) {
                (true, _) => (gpui_kit::transparent_black(), theme.t_1),
                (false, true) => (colour(theme.pressed_paper), theme.t_1),
                (false, false) => (gpui_kit::transparent_black(), theme.t_3),
            };
            let to = (ground, colour(ink));
            let ground = eased((id.clone(), "ground"), to.0, window, cx);
            let ink = eased((id.clone(), "ink"), to.1, window, cx);
            let mut segment = div()
                .id(id.clone())
                .role(Role::MenuItemRadio)
                .aria_label(option.label.clone())
                .when_some(option.description.clone(), |segment, description| {
                    segment.aria_description(description)
                })
                .aria_toggled(match checked {
                    true => accesskit::Toggled::True,
                    false => accesskit::Toggled::False,
                })
                .track_focus(&focus)
                .flex()
                // `.option`: `flex: 1 1 auto`, each as wide as its words and a like share of the room left.
                .flex_auto()
                .min_w(px(0.))
                .items_center()
                .justify_center()
                .h(px(24.))
                .px(px(9.))
                .rounded(px(6.))
                .text_size(px(11.5))
                .whitespace_nowrap()
                // `.option`'s `transition: background, color` over `--fast`: its ground and its words ease to what
                // its state makes them, as a Segmented's option's do.
                .bg(ground)
                .text_color(ink)
                .map(
                    |segment| match (checked, highlighted || pointer.hovered, pointer.held) {
                        (true, _, _) => segment.font_weight(gpui_kit::FontWeight(550.)).when(
                            pointer.focus_visible && highlighted,
                            |segment| {
                                // `.segment[aria-checked='true']:focus-visible`: lifted, under its ring.
                                let mut lift = shadows(theme.lift);
                                lift.push(edge(1.5, colour(theme.signal)));
                                segment.shadow(lift)
                            },
                        ),
                        (false, _, true) | (false, true, _) => segment
                            .when(pointer.focus_visible && highlighted, |segment| {
                                segment.shadow(vec![edge(1.5, colour(theme.signal))])
                            }),
                        (false, false, false) => segment,
                    },
                )
                .child(option.label.clone());
            if !menu.closing {
                segment = Pointer::track(&id, segment, window, cx);
                let (on_up, on_key) = (self.on_change.clone(), self.on_change.clone());
                let (value_up, value_key) = (option.value.clone(), option.value.clone());
                let (focus_move, menu_key) = (focus.clone(), menu.clone());
                segment = segment
                    .on_mouse_move(move |_, window, cx| {
                        if !focus_move.is_focused(window) {
                            focus_move.focus(window, cx);
                        }
                    })
                    // Told only of a change, as a radio group tells it.
                    .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                        if let Some(on) = on_up.as_ref().filter(|_| !checked) {
                            on(value_up.clone(), window, cx);
                        }
                        cx.stop_propagation();
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        let space = key == "space" && !menu_key.typing_ahead(cx);
                        if key == "enter" || space {
                            if let Some(on) = on_key.as_ref().filter(|_| !checked) {
                                on(value_key.clone(), window, cx);
                            }
                            cx.stop_propagation();
                        }
                    });
            }
            crate::observe::say_colours(Some(ground), ink);
            let segment = segment.observe();
            // Going, it is no node any longer: the web's motion capture follows its element, by its class.
            match menu.closing {
                true => segment
                    .played_part("option", (ground, ink) != to)
                    .into_any_element(),
                false => segment.into_any_element(),
            }
        });
        let options: Vec<AnyElement> = options.collect();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(9.))
            .pt(px(6.))
            .pb(px(7.))
            // The group's name, which is read with it.
            .child(Unsaid::new(
                div()
                    .text_size(px(12.5))
                    .text_color(colour(theme.t_1))
                    .child(self.label.clone()),
            ))
            .child(
                div()
                    .id(group_id)
                    .role(Role::Group)
                    .aria_label(self.label)
                    .relative()
                    .flex()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(px(8.))
                    .bg(colour(theme.segment_track))
                    .children(options)
                    .observe(),
            )
            .into_any_element()
    }
}

/// A setting that is on or off, taking effect at once, drawn as a switch at the row's end; the menu stays open.
#[derive(IntoElement)]
pub struct MenuSwitchItem {
    label: SharedString,
    checked: bool,
    note: Option<SharedString>,
    description: Option<SharedString>,
    held: bool,
    disabled: bool,
    on_checked_change: Option<On<bool>>,
    on_held: Option<On<MenuPick>>,
}

impl MenuSwitchItem {
    pub fn new(label: impl Into<SharedString>, checked: bool) -> MenuSwitchItem {
        MenuSwitchItem {
            label: label.into(),
            checked,
            note: None,
            description: None,
            held: false,
            disabled: false,
            on_checked_change: None,
            on_held: None,
        }
    }

    /// A line under the label that always shows, such as what holds it on.
    pub fn note(mut self, note: impl Into<SharedString>) -> MenuSwitchItem {
        self.note = Some(note.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> MenuSwitchItem {
        self.description = Some(description.into());
        self
    }

    /// Held on by something above it, as a project's rule holds a task's.
    pub fn held(mut self, held: bool) -> MenuSwitchItem {
        self.held = held;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> MenuSwitchItem {
        self.disabled = disabled;
        self
    }

    pub fn on_checked_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> MenuSwitchItem {
        self.on_checked_change = Some(Rc::new(on));
        self
    }

    /// Where it is held, what holds it opens instead, and the menu shuts.
    pub fn on_held(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> MenuSwitchItem {
        self.on_held = Some(Rc::new(move |_, window, cx| on(window, cx)));
        self
    }
}

impl RenderOnce for MenuSwitchItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(menu) = provided::<MenuCx>() else {
            return div().into_any_element();
        };
        let theme = cx.theme().tokens;
        let on = self.checked || self.held;
        let opens = self.held && self.on_held.is_some();
        let disabled = self.disabled || (self.held && !opens);
        let foot = menu.foot;
        let tall = self.note.is_some() || (self.description.is_some() && !foot);
        let props = ItemProps {
            hint: self.note.clone(),
            description: self.description.clone(),
            kbd: None,
            disabled,
            keep_open: !opens,
        };
        let (id, focus) = menu.enter(
            self.label.clone(),
            disabled,
            self.description.clone(),
            window,
            cx,
        );
        let forced = forced::take(Kind::new("div").role("menuitemcheckbox"));
        let pointer = Pointer::read(&id, &focus, forced, window, cx);
        let highlighted = focus.is_focused(window) || forced.focus;
        // `<span class="switch held?" aria-hidden aria-checked><span class="knob" /></span>`, the Switch's own
        // module on spans: its fill eases and its knob slides as a switch's do, each named to motion as the web's.
        // The pointer never reaches it (`pointer-events: none`): the row is what is pressed.
        let track = el(&SWITCH, "switch")
            .tag("span")
            .attr("aria-hidden", "true")
            .attr("aria-checked", if on { "true" } else { "false" })
            .id((id.clone(), "switch"))
            .state(State::Hover, false)
            .state(State::Active, false)
            // `.tall > .switch` and `.held`.
            .when(tall, |track| track.style("margin-top", "1px"))
            .when(self.held, |track| track.style("opacity", "0.45"))
            .child(
                el(&SWITCH, "knob")
                    .tag("span")
                    .on(div().id((id.clone(), "knob")))
                    .finish(|knob| knob.part("knob").into_any_element()),
            );
        let text = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(self.label.clone()),
            )
            .when_some(self.note.clone(), |text, note| {
                text.child(
                    div()
                        .text_size(px(11.))
                        .line_height(Line::Times(1.4))
                        // `.item[data-disabled] :where(*)`: all of a row that can't be chosen is in its ink, the
                        // line under its label too (only a `.description` is still read).
                        .text_color(colour(if disabled { theme.t_4 } else { theme.t_3 }))
                        .child(note),
                )
            })
            .when_some(
                self.description.clone().filter(|_| !foot),
                |text, description| {
                    text.child(
                        div()
                            .text_size(px(11.5))
                            .line_height(Line::Times(1.4))
                            .text_color(colour(theme.t_3))
                            .child(description),
                    )
                },
            );
        let background = match (pointer.held && !disabled, highlighted || pointer.hovered) {
            (true, _) => Some(theme.pressed_paper),
            (false, true) => Some(theme.hover_paper),
            (false, false) => None,
        };
        let mut item = div()
            .id(id.clone())
            .role(if opens {
                Role::MenuItem
            } else {
                Role::MenuItemCheckBox
            })
            .aria_label(self.label.clone())
            .when_some(described(&props), |item, described| {
                item.aria_description(described)
            })
            .when(!opens, |item| {
                item.aria_toggled(match on {
                    true => accesskit::Toggled::True,
                    false => accesskit::Toggled::False,
                })
            })
            .track_focus(&focus)
            .flex()
            .gap(px(12.))
            .px(px(9.))
            .rounded(px(6.))
            .text_size(px(12.5))
            .text_color(colour(if disabled { theme.t_4 } else { theme.t_1 }))
            .map(|item| match tall {
                true => item.min_h(px(30.)).py(px(7.)).items_start(),
                false => item.h(px(30.)).items_center(),
            })
            .when_some(background, |item, background| item.bg(colour(background)))
            .when(pointer.focus_visible && highlighted, |item| {
                item.shadow(vec![edge(1.5, colour(theme.signal))])
            })
            .child(text)
            .child(track);
        if !menu.closing {
            item = Pointer::track(&id, item, window, cx);
            let focus_move = focus.clone();
            let moving = menu.clone();
            item = item.on_mouse_move(move |_, window, cx| match disabled {
                false if !focus_move.is_focused(window) => focus_move.focus(window, cx),
                true if !moving.content.is_focused(window) => moving.content.focus(window, cx),
                _ => {}
            });
            if !disabled {
                let kind = Rc::new(match self.on_held.clone().filter(|_| opens) {
                    Some(on_held) => ItemKind::Command {
                        on_select: Some(on_held),
                    },
                    None => ItemKind::Checkbox {
                        checked: on,
                        on_checked_change: self.on_checked_change.clone(),
                    },
                });
                let keep_open = !opens;
                let (menu_up, kind_up) = (menu.clone(), kind.clone());
                let (menu_key, kind_key) = (menu.clone(), kind);
                item = item
                    .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                        picked(&kind_up, None, MenuPick::default(), window, cx);
                        menu_up.pick(keep_open, window, cx);
                        cx.stop_propagation();
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        let space = key.key == "space";
                        if !(key.key == "enter" || space) || (space && menu_key.typing_ahead(cx)) {
                            return;
                        }
                        picked(&kind_key, None, MenuPick::default(), window, cx);
                        menu_key.pick(keep_open, window, cx);
                        cx.stop_propagation();
                    });
            }
        }
        // Held without what it opens, it is only shown: disabled, as the web's `disabled || held`.
        let item = item
            .aria(Aria {
                disabled,
                ..Aria::default()
            })
            .observe();
        Revealed::new(item, focus.is_focused(window), &menu.reveal).into_any_element()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod plays {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Duration,
    };

    use gpui_kit::{
        IntoElement as _, Modifiers, ParentElement as _, Styled as _, VisualTestContext, accesskit,
        div, prelude::FluentBuilder as _, px,
    };

    use super::{Menu, MenuItem, MenuProps, MenuRadioGroup, MenuRadioItem};
    use crate::harness::{after, app, click, keys, nodes, open};
    use crate::primitives::{Button, Dialog};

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

    fn has(role: accesskit::Role, cx: &mut VisualTestContext) -> bool {
        nodes(cx).iter().any(|node| node.node.role() == role)
    }

    /// A menu of `n` items, open from the start.
    fn opened(n: usize) -> &'static mut VisualTestContext {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, move |_, _| {
            let mut menu =
                Menu::new("pages", Button::new("pages", "Pages"), "Pages").props(MenuProps {
                    label: "Pages".into(),
                    default_open: true,
                    ..MenuProps::default()
                });
            for item in 0..n {
                menu = menu.child(MenuItem::new(format!("Page {item}")).on_select(|_, _, _| {}));
            }
            menu.into_any_element()
        });
        after(Duration::from_secs(1), cx);
        cx
    }

    /// Tab stays in an open menu, as Radix's menu content prevents it, in the app's window too.
    #[test]
    fn tab_stays_in_the_menu() {
        let cx = opened(3);
        keys("down", cx);
        let focused = |cx: &mut VisualTestContext| cx.update(|window, cx| window.focused(cx));
        let before = focused(cx);
        keys("tab shift-tab", cx);
        assert_eq!(focused(cx), before);
        assert!(has(accesskit::Role::Menu, cx));
    }

    /// The arrows keep the item they move to in sight.
    #[test]
    fn the_arrows_scroll_to_the_item() {
        let cx = opened(60);
        let menu = named(accesskit::Role::Menu, "Pages", cx).bounds;
        keys("end", cx);
        after(Duration::from_millis(100), cx);
        let last = named(accesskit::Role::MenuItem, "Page 59", cx).bounds;
        assert!(menu.contains(&last.center()), "{last:?} in {menu:?}");
        assert!(
            !named(accesskit::Role::MenuItem, "Page 0", cx).visible,
            "the menu scrolled"
        );
        keys("home", cx);
        after(Duration::from_millis(100), cx);
        let first = named(accesskit::Role::MenuItem, "Page 0", cx).bounds;
        assert!(menu.contains(&first.center()), "{first:?} in {menu:?}");
    }

    /// A menu opened by an icon button with a tooltip of its own (a board lane's sort) gives focus back to it too.
    #[test]
    fn focus_goes_back_to_an_icon_button_with_a_tooltip() {
        use crate::{
            foundations::IconName,
            primitives::{IconButton, IconButtonSize, Placement},
        };
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            div()
                .child(
                    Menu::new(
                        "sort",
                        IconButton::new("sort-button", IconName::Sort, "Sort Running")
                            .size(IconButtonSize::Small)
                            .tooltip(Some(Placement::Below)),
                        "Order",
                    )
                    .child(
                        MenuRadioGroup::new("Order", "started")
                            .on_change(|_, _, _| {})
                            .child(MenuRadioItem::new("started", "Oldest first"))
                            .child(MenuRadioItem::new("status", "Status")),
                    ),
                )
                .into_any_element()
        });
        click(
            named(accesskit::Role::Button, "Sort Running", cx)
                .bounds
                .center(),
            cx,
        );
        after(Duration::from_secs(1), cx);
        click(
            named(accesskit::Role::MenuItemRadio, "Status", cx)
                .bounds
                .center(),
            cx,
        );
        after(Duration::from_secs(1), cx);
        assert!(!has(accesskit::Role::Menu, cx));
        // Given back, the focus shows its tooltip: the press that opened the menu gave it none.
        named(accesskit::Role::Tooltip, "Sort Running", cx);
        keys("enter", cx);
        after(Duration::from_secs(1), cx);
        named(accesskit::Role::Menu, "Order", cx);
    }

    /// A dialog an item opened keeps the focus it took: the menu leaves after it, and gives none back behind it.
    #[test]
    fn a_dialog_its_item_opens_keeps_focus() {
        let (shown, pressed) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let presses = pressed.clone();
        let app = Box::leak(Box::new(app()));
        let cx = open(app, move |_, _| {
            let (opens, closes, pressed) = (shown.clone(), shown.clone(), pressed.clone());
            div()
                .child(
                    Menu::new("more", Button::new("more", "More"), "More").child(
                        MenuItem::new("Connect…").on_select(move |_, window, _| {
                            opens.set(true);
                            window.refresh();
                        }),
                    ),
                )
                .when(shown.get(), |page| {
                    page.child(
                        Dialog::new("connect", "Connect", move |window, _| {
                            closes.set(false);
                            window.refresh();
                        })
                        .actions([Button::new("later", "Not now")
                            .on_click(move |_, _, _| pressed.set(pressed.get() + 1))
                            .into_any_element()]),
                    )
                })
                .into_any_element()
        });
        let button = named(accesskit::Role::Button, "More", cx).bounds.center();
        click(button, cx);
        after(Duration::from_secs(1), cx);
        keys("down", cx);
        keys("enter", cx);
        after(Duration::from_secs(1), cx);
        assert!(!has(accesskit::Role::Menu, cx));
        // Its one button has focus, and Tab goes round to it.
        keys("enter", cx);
        assert_eq!(presses.get(), 1);
        keys("tab", cx);
        keys("enter", cx);
        assert_eq!(presses.get(), 2);
        keys("escape", cx);
        after(Duration::from_secs(1), cx);
        assert!(!has(accesskit::Role::Dialog, cx));
    }

    /// An item's key is read though its letter is in the item's name, a setting's name once, and the button's own tip shows as
    /// the focus comes back to it: the press that opened the menu isn't what brought that.
    #[test]
    fn its_keys_are_read_and_its_buttons_tip_shows_once_it_has_gone() {
        use crate::{
            foundations::IconName,
            primitives::{IconButton, MenuSegment, MenuSegments},
        };

        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            let trigger = IconButton::new("trigger", IconName::Sort, "Other");
            Menu::new("more", trigger, "Other")
                .child(MenuItem::new("Conversation").kbd("c"))
                .child(MenuItem::new("Board").kbd("x"))
                .child(MenuSegments::new(
                    "Resolve conflicts",
                    "on",
                    vec![MenuSegment {
                        value: "on".into(),
                        label: "Always".into(),
                        description: None,
                    }],
                ))
                .into_any_element()
        });
        let button = named(accesskit::Role::Button, "Other", cx).bounds.center();
        click(button, cx);
        after(Duration::from_millis(300), cx);
        let read = |cx: &mut gpui_kit::VisualTestContext| -> Vec<String> {
            let tree = cx.update(|window, cx| window.read_accessibility_tree(cx));
            (tree.expect("a tree").nodes.iter())
                .filter_map(|(_, node)| node.value().map(str::to_owned))
                .collect()
        };
        let said = read(cx);
        for key in ["c", "x"] {
            assert_eq!(said.iter().filter(|one| *one == key).count(), 1, "{said:?}");
        }
        assert!(
            !said
                .iter()
                .any(|one| one.eq_ignore_ascii_case("resolve conflicts")),
            "{said:?}"
        );
        assert!(!has(accesskit::Role::Tooltip, cx));
        keys("down", cx);
        keys("enter", cx);
        after(Duration::from_secs(1), cx);
        assert!(!has(accesskit::Role::Menu, cx));
        assert!(has(accesskit::Role::Tooltip, cx));
    }

    /// While letters typed add up, Space is one of them, on a setting's choices as on any item (Radix's `isTypingAhead`): it
    /// chooses once they no longer do, and Enter chooses at once.
    #[test]
    fn space_after_letters_chooses_none_of_a_settings_choices() {
        use crate::{
            harness::{Count, typed},
            primitives::{MenuSegment, MenuSegments},
        };

        let chosen = Count::default();
        let app = Box::leak(Box::new(app()));
        let told = chosen.clone();
        let cx = open(app, move |_, _| {
            let told = told.clone();
            let segment = |value: &'static str, label: &'static str| MenuSegment {
                value: value.into(),
                label: label.into(),
                description: None,
            };
            Menu::new("more", Button::new("trigger", "Other"), "Other")
                .child(
                    MenuSegments::new(
                        "Resolve conflicts",
                        "on",
                        vec![segment("on", "Always"), segment("off", "Never")],
                    )
                    .on_change(move |_, _, _| told.bump()),
                )
                .into_any_element()
        });
        let button = named(accesskit::Role::Button, "Other", cx).bounds.center();
        click(button, cx);
        after(Duration::from_millis(300), cx);
        typed("n", cx);
        keys("space", cx);
        assert_eq!(chosen.get(), 0, "Space is a letter still");
        typed("n", cx);
        keys("enter", cx);
        assert_eq!(chosen.get(), 1);
        after(Duration::from_millis(1100), cx);
        keys("space", cx);
        assert_eq!(chosen.get(), 2);
    }

    /// Going, a menu has no focus, nor what is around it, as `inert` has it on the web: its button takes it once the menu
    /// has gone, and a key meanwhile isn't its button's.
    #[test]
    fn nothing_has_the_focus_as_it_goes() {
        use gpui_kit::InteractiveElement as _;

        let app = Box::leak(Box::new(app()));
        let around: Rc<std::cell::RefCell<Option<gpui_kit::FocusHandle>>> = Rc::default();
        let kept = around.clone();
        let cx = open(app, move |_, cx| {
            let around = kept
                .borrow_mut()
                .get_or_insert_with(|| cx.focus_handle())
                .clone();
            let menu = Menu::new("more", Button::new("trigger", "More"), "More for this task")
                .child(MenuItem::new("Go on"));
            div().track_focus(&around).child(menu).into_any_element()
        });
        let within = |cx: &mut gpui_kit::VisualTestContext| {
            let around = around.borrow().clone().expect("drawn");
            cx.update(|window, cx| around.contains_focused(window, cx))
        };
        let button = named(accesskit::Role::Button, "More", cx).bounds.center();
        click(button, cx);
        after(Duration::from_millis(300), cx);
        keys("down", cx);
        assert!(within(cx));
        keys("escape", cx);
        after(Duration::from_millis(16), cx);
        assert!(has(accesskit::Role::Menu, cx), "still going");
        assert!(!within(cx));
        // Enter now opens nothing: the button doesn't have it yet.
        keys("enter", cx);
        after(Duration::from_secs(1), cx);
        assert!(!has(accesskit::Role::Menu, cx));
        assert!(within(cx), "its button has it, the menu gone");
        keys("enter", cx);
        after(Duration::from_millis(300), cx);
        assert!(has(accesskit::Role::Menu, cx));
    }

    /// `MenuFocus.test.tsx`: a menu that goes gives focus back to its button.
    #[test]
    fn focus_goes_back_to_its_button() {
        let app = Box::leak(Box::new(app()));
        let cx = open(app, |_, _| {
            div()
                .flex()
                .gap(px(8.))
                .child(
                    Menu::new("pages", Button::new("pages", "Pages"), "Pages")
                        .child(MenuItem::new("Marks").on_select(|_, _, _| {})),
                )
                .child(
                    Menu::new("download", Button::new("download", "Download"), "Download")
                        .child(MenuItem::new("PNG").on_select(|_, _, _| {})),
                )
                .into_any_element()
        });
        click(
            named(accesskit::Role::Button, "Pages", cx).bounds.center(),
            cx,
        );
        after(Duration::from_secs(1), cx);
        click(
            named(accesskit::Role::MenuItem, "Marks", cx)
                .bounds
                .center(),
            cx,
        );
        after(Duration::from_secs(1), cx);
        assert!(!has(accesskit::Role::Menu, cx));
        // Focus is on its button: Enter opens it again.
        keys("enter", cx);
        after(Duration::from_secs(1), cx);
        named(accesskit::Role::Menu, "Pages", cx);
        keys("escape", cx);
        after(Duration::from_secs(1), cx);
        // Another menu opened as the first goes keeps focus, and stays open.
        click(
            named(accesskit::Role::Button, "Pages", cx).bounds.center(),
            cx,
        );
        after(Duration::from_secs(1), cx);
        click(
            named(accesskit::Role::MenuItem, "Marks", cx)
                .bounds
                .center(),
            cx,
        );
        click(
            named(accesskit::Role::Button, "Download", cx)
                .bounds
                .center(),
            cx,
        );
        after(Duration::from_secs(1), cx);
        named(accesskit::Role::Menu, "Download", cx);
        // Focus is in it: the arrows move in it, and Enter picks its item, which shuts it.
        keys("down enter", cx);
        after(Duration::from_secs(1), cx);
        assert!(!has(accesskit::Role::Menu, cx));
    }

    /// `MenuPick.test.tsx`: an item says it was picked apart where ⌘, Ctrl or Shift was held, and forgets it.
    #[test]
    fn a_pick_says_whether_it_was_apart() {
        let picks = Rc::new(RefCell::new(Vec::new()));
        let app = Box::leak(Box::new(app()));
        let seen = picks.clone();
        let cx = open(app, move |_, _| {
            let seen = seen.clone();
            Menu::new("spaces", Button::new("spaces", "Workspaces"), "Workspaces")
                .child(
                    MenuItem::new("studio")
                        .on_select(move |pick, _, _| seen.borrow_mut().push(pick.apart)),
                )
                .into_any_element()
        });
        let pick = |modifiers: Modifiers, cx: &mut VisualTestContext| {
            click(
                named(accesskit::Role::Button, "Workspaces", cx)
                    .bounds
                    .center(),
                cx,
            );
            after(Duration::from_secs(1), cx);
            let item = named(accesskit::Role::MenuItem, "studio", cx)
                .bounds
                .center();
            cx.simulate_click(item, modifiers);
            after(Duration::from_secs(1), cx);
        };
        pick(Modifiers::none(), cx);
        pick(Modifiers::command(), cx);
        pick(Modifiers::shift(), cx);
        pick(Modifiers::none(), cx);
        // From the keyboard, Shift and Enter.
        click(
            named(accesskit::Role::Button, "Workspaces", cx)
                .bounds
                .center(),
            cx,
        );
        after(Duration::from_secs(1), cx);
        keys("down shift-enter", cx);
        assert_eq!(*picks.borrow(), [false, true, true, false, true]);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::SharedString;

    use super::next_match;

    fn texts(words: &[&str]) -> Vec<SharedString> {
        words
            .iter()
            .map(|word| SharedString::from(word.to_string()))
            .collect()
    }

    #[test]
    fn typing_goes_to_the_next_item_that_starts_so() {
        let items = texts(&["Low", "Medium", "High", "Highest", "Max"]);
        assert_eq!(next_match(&items, "h", None), Some(2));
        // A letter again steps on to the next it starts.
        assert_eq!(next_match(&items, "hh", Some(2)), Some(3));
        assert_eq!(next_match(&items, "hhh", Some(3)), Some(2));
        // Letters that run on keep to the item they still match.
        assert_eq!(next_match(&items, "hig", Some(2)), None);
        assert_eq!(next_match(&items, "highe", Some(2)), Some(3));
        assert_eq!(next_match(&items, "M", Some(0)), Some(1));
        assert_eq!(next_match(&items, "m", Some(1)), Some(4));
        assert_eq!(next_match(&items, "z", Some(1)), None);
    }
}

#[cfg(all(test, feature = "test-support"))]
mod keys {
    use std::time::Duration;

    use gpui_kit::{
        IntoElement as _, KeyDownEvent, Keystroke, ParentElement as _, VisualTestContext,
    };

    use super::{Menu, MenuItem};
    use crate::harness::{Count, after, app, click, inside, keys, open};
    use crate::primitives::Button;

    fn letter(letter: &str, cx: &mut VisualTestContext) {
        cx.simulate_event(KeyDownEvent {
            keystroke: Keystroke {
                key: letter.into(),
                key_char: Some(letter.into()),
                ..Keystroke::default()
            },
            is_held: false,
            prefer_character_input: false,
        });
    }

    /// A menu has its letters while it is open; shut, the next key is the page's, though it hasn't faded out yet.
    #[test]
    fn a_key_pressed_as_it_goes_is_the_pages() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Menu::new("more", Button::new("trigger", "More"), "More for this task")
                .child(MenuItem::new("Go on"))
                .child(MenuItem::new("Graph"))
                .into_any_element()
        });
        let heard = Count::default();
        let _hears = cx.update(|_, cx| {
            let heard = heard.clone();
            cx.observe_keystrokes(move |event, _, _| {
                if event.keystroke.key == "g" {
                    heard.bump();
                }
            })
        });
        click(inside(10., 10.), cx);
        after(Duration::from_millis(300), cx);
        keys("down", cx);
        letter("g", cx);
        assert_eq!(heard.get(), 0);
        keys("escape", cx);
        letter("g", cx);
        assert_eq!(heard.get(), 1);
    }

    /// Another app come to the front shuts it, as a browser's window losing its focus does; the window back, it stays shut.
    #[test]
    fn another_window_coming_to_the_front_shuts_it() {
        let mut app = app();
        let shuts = Count::default();
        let told = shuts.clone();
        let cx = open(&mut app, move |_, _| {
            let told = told.clone();
            Menu::new("more", Button::new("trigger", "More"), "More for this task")
                .child(MenuItem::new("Go on"))
                .on_open_change(move |open, _, _| {
                    if !open {
                        told.bump();
                    }
                })
                .into_any_element()
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        click(inside(10., 10.), cx);
        after(Duration::from_millis(300), cx);
        assert_eq!(shuts.get(), 0);
        cx.deactivate_window();
        cx.run_until_parked();
        assert_eq!(shuts.get(), 1);
        // Shut, it hears no more of it.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.deactivate_window();
        cx.run_until_parked();
        assert_eq!(shuts.get(), 1);
    }
}
