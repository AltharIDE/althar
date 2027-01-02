//! `browser/PagePanel`: a web page beside the conversation, on its workbench, or in a tab of its own (ADR-100). Its head
//! is the browser's bar: back, forward and reload, the address in the page's own session, then the size the page is
//! laid out at, Comment, Open in your browser, Open as a tab (or back beside the conversation), and Close. Under it,
//! one quiet line where something was refused, sent out or asked for (`PageLine`), and the page itself, which the host
//! draws in its place (`PageFrame`). Escape closes it while focus is in it, never while it is in the page.
//!
//! It is the web's `SidePanel` with its own head: the shell below is that primitive's, drawn from its module so the
//! panel's `container-type` and its head's gap and padding (`headClassName`) are the page's own classes over it. The
//! address is a single-line input kept as the web keeps it: at rest the address without what goes without saying;
//! focused, the full address, selected; what was typed and not sent is kept while focus goes and comes back, and
//! dropped when it is sent, put back with Escape, or the page goes elsewhere while the field is at rest.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, Live},
    control::focus_as_drawn,
    css::{El, Module, el},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, LineInput,
        LinkButton, Menu, MenuRadioGroup, MenuRadioItem, OpenWith, Opening, Placement, Popover,
        Tipped, Tooltip, after_frame,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Subscription, WeakFocusHandle,
    Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("browser/PagePanel/PagePanel.module.css");
static SIDE: Module = Module::new("primitives/SidePanel/SidePanel.module.css");

/// A size the page can be laid out at, as the Viewport menu offers it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageViewportOption {
    pub value: SharedString,
    pub label: SharedString,
    /// Its size, formatted: `390 × 844`.
    #[serde(default)]
    pub hint: Option<SharedString>,
}

/// Where the panel is: beside the conversation, or in a tab of its own; each offers the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Docked {
    Beside,
    Tab,
}

/// What a story's JSON gives the panel beside its handlers, its line and its page.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePanelProps {
    /// What the address field shows at rest: the address without what goes without saying.
    pub address: SharedString,
    /// The address in full, as the field shows it to edit.
    pub full: SharedString,
    #[serde(default)]
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    /// How long the page's cookies are kept, in words that follow "Cookies kept": "until the task is done".
    pub keep: SharedString,
    pub viewport: SharedString,
    pub viewports: Vec<PageViewportOption>,
    #[serde(default)]
    pub pointing: bool,
    /// Comment's key, shown in its tooltip; the host binds it.
    #[serde(default)]
    pub comment_key: Option<SharedString>,
    #[serde(default)]
    pub docked: Option<Docked>,
    /// Whose session it is, as the session's facts are headed; a task's unless it says.
    #[serde(default)]
    pub session_title: Option<SharedString>,
    /// What it is apart from, in its facts; a task's unless it says.
    #[serde(default)]
    pub session_apart: Option<SharedString>,
    /// What takes it back from its tab; "Back beside the conversation" unless it says.
    #[serde(default)]
    pub beside_label: Option<SharedString>,
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type ActWith = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// A web page beside the conversation.
#[derive(IntoElement)]
pub struct PagePanel {
    id: ElementId,
    props: PagePanelProps,
    on_back: Option<Act>,
    on_forward: Option<Act>,
    on_reload: Option<Act>,
    on_stop: Option<Act>,
    on_navigate: Option<ActWith>,
    on_change_keep: Option<Act>,
    on_clear: Option<Act>,
    on_viewport: Option<ActWith>,
    on_comment: Option<Act>,
    on_outside: Option<Act>,
    on_dock: Option<Act>,
    on_close: Option<Act>,
    asks_address: Option<Rc<Cell<bool>>>,
    line: Option<AnyElement>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl PagePanel {
    pub fn new(id: impl Into<ElementId>, props: PagePanelProps) -> PagePanel {
        PagePanel {
            id: id.into(),
            props,
            on_back: None,
            on_forward: None,
            on_reload: None,
            on_stop: None,
            on_navigate: None,
            on_change_keep: None,
            on_clear: None,
            on_viewport: None,
            on_comment: None,
            on_outside: None,
            on_dock: None,
            on_close: None,
            asks_address: None,
            line: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Gives the address the keys as the panel is next drawn, once this says so; it is let go then.
    pub fn asks_address(mut self, asks: Rc<Cell<bool>>) -> PagePanel {
        self.asks_address = Some(asks);
        self
    }

    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_back = Some(Rc::new(on));
        self
    }

    pub fn on_forward(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_forward = Some(Rc::new(on));
        self
    }

    pub fn on_reload(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_reload = Some(Rc::new(on));
        self
    }

    /// Stop, in Reload's place while the page loads; without it, Reload stays.
    pub fn on_stop(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_stop = Some(Rc::new(on));
        self
    }

    /// An address the person typed and confirmed with Enter.
    pub fn on_navigate(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> PagePanel {
        self.on_navigate = Some(Rc::new(on));
        self
    }

    /// Changes how long the cookies are kept: where the setting is. Without it, no Change.
    pub fn on_change_keep(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_change_keep = Some(Rc::new(on));
        self
    }

    pub fn on_clear(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_clear = Some(Rc::new(on));
        self
    }

    pub fn on_viewport(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> PagePanel {
        self.on_viewport = Some(Rc::new(on));
        self
    }

    /// Points at the page to comment; without it, no Comment, as before anything has loaded.
    pub fn on_comment(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_comment = Some(Rc::new(on));
        self
    }

    pub fn on_outside(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_outside = Some(Rc::new(on));
        self
    }

    /// Where it is says which way this goes (`docked` in the props); without it, neither.
    pub fn on_dock(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_dock = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PagePanel {
        self.on_close = Some(Rc::new(on));
        self
    }

    /// One quiet line under the bar: a [`PageLine`].
    pub fn line(mut self, line: impl IntoElement) -> PagePanel {
        self.line = Some(line.into_any_element());
        self
    }
}

impl gpui_kit::ParentElement for PagePanel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for PagePanel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What the panel keeps while it is open: where focus was as it opened, to give it back as it closes.
struct Opened {
    focus: FocusHandle,
    back: Option<WeakFocusHandle>,
    opened: bool,
}

/// What the address keeps, and what its input's subscription reads of the frame it is in.
struct Address {
    editing: bool,
    /// Whether the field had focus as it was last drawn.
    focused: bool,
    /// What the person typed and hasn't sent or put back, `None` where nothing is.
    typed: Option<SharedString>,
    typed_on: SharedString,
    full: SharedString,
    on_navigate: Option<ActWith>,
    subscription: Option<Subscription>,
}

/// An opener that is the button as the page's class dresses it, told what the overlay says of it.
fn dressed_button(button: Button, class: &'static str, pressed: Option<bool>) -> OpenWith {
    OpenWith(Box::new(move |opening: Opening| {
        let mut button = button.track_focus(&opening.focus);
        if let Some(popup) = opening.popup {
            button = button.has_popup(popup);
        }
        if let Some(expanded) = opening.expanded {
            button = button.expanded(expanded);
        }
        if let Some(description) = opening.description {
            button = button.description(description);
        }
        (dress(class, button, pressed), true)
    }))
}

fn dressed_icon(button: IconButton, class: &'static str) -> OpenWith {
    OpenWith(Box::new(move |opening: Opening| {
        let mut button = button.track_focus(&opening.focus);
        if let Some(popup) = opening.popup {
            button = button.has_popup(popup);
        }
        if let Some(expanded) = opening.expanded {
            button = button.expanded(expanded);
        }
        // On the button itself, so the kit's own rules are weighed against the class as the web weighs them: open, its
        // `.default[aria-expanded='true']` outranks the ink the class has it in at rest.
        if !class.is_empty() {
            button = button.dressed(move |root| root.class(&STYLES, class));
        }
        (button.into_any_element(), true)
    }))
}

/// `<Component className={s.class} />`, where there is a class.
fn dress<E: Styled + IntoElement + 'static>(
    class: &'static str,
    component: E,
    pressed: Option<bool>,
) -> AnyElement {
    match class {
        "" => component.into_any_element(),
        class => El::new()
            .class(&STYLES, class)
            .when_some(pressed, |el, pressed| {
                el.attr("aria-pressed", if pressed { "true" } else { "false" })
            })
            .styling(component)
            .into_any_element(),
    }
}

impl RenderOnce for PagePanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.browser.page_panel;
        let side = &words().kit.primitives.side_panel;
        let id = self.id.clone();
        let props = self.props;
        let none: Act = Rc::new(|_, _| {});
        let act = |on: &Option<Act>| on.clone().unwrap_or_else(|| none.clone());

        // The panel's own focus, taken as it opens and given back as it closes.
        let opened = window.use_passing_state((id.clone(), "panel"), cx, |window, cx| {
            let handle = window.window_handle();
            cx.on_release(move |opened: &mut Opened, cx| {
                if let Some(back) = opened.back.as_ref().and_then(WeakFocusHandle::upgrade) {
                    cx.defer(move |cx| {
                        handle
                            .update(cx, |_, window, cx| back.focus(window, cx))
                            .ok();
                    });
                }
            })
            .detach();
            Opened {
                focus: cx.focus_handle(),
                back: None,
                opened: false,
            }
        });
        let focus = opened.read(cx).focus.clone();
        if !opened.read(cx).opened {
            let back = window.focused(cx).map(|focused| focused.downgrade());
            opened.update(cx, |opened, _| {
                opened.back = back;
                opened.opened = true;
            });
            let focus = focus.clone();
            after_frame(window, cx, move |window, cx| focus.focus(window, cx));
        }

        // The address.
        let kept = window.use_keyed_state((id.clone(), "address"), cx, |_, _| Address {
            editing: false,
            focused: false,
            typed: None,
            typed_on: props.full.clone(),
            full: props.full.clone(),
            on_navigate: None,
            subscription: None,
        });
        kept.update(cx, |kept, _| {
            kept.full = props.full.clone();
            kept.on_navigate = self.on_navigate.clone();
            if kept.typed_on != props.full {
                kept.typed_on = props.full.clone();
                if !kept.editing {
                    kept.typed = None;
                }
            }
        });
        let input = window.use_keyed_state((id.clone(), "field"), cx, |window, cx| {
            InputState::new(window, cx)
                .placeholder(t.address)
                .default_value(props.address.clone())
        });
        let theme = cx.theme().tokens;
        input.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle {
                foreground: althar_kit::theme::colour(theme.t_1),
                muted_foreground: althar_kit::theme::colour(theme.t_3),
                caret: althar_kit::theme::colour(theme.t_1),
                selection: althar_kit::theme::colour(theme.selection),
                ..InputEditorStyle::default()
            })
        });
        // Focus coming and going, as the field's own: it shows the full address, selected, or what was typed and not
        // sent, with its caret at the end; at rest it shows the page's address.
        let handle = input.read(cx).focus_handle(cx);
        if (self.asks_address.as_ref()).is_some_and(|asks| asks.take()) {
            focus_as_drawn(&handle, window, cx);
        }
        let focused = handle.is_focused(window);
        if focused != kept.read(cx).focused {
            kept.update(cx, |kept, _| {
                kept.focused = focused;
                kept.editing = focused;
            });
            if focused {
                let (typed, full) = (kept.read(cx).typed.clone(), props.full.clone());
                input.update(cx, |input, cx| match typed {
                    Some(typed) => input.set_value(typed, window, cx),
                    None => {
                        input.set_value(full, window, cx);
                        input.select_all(window, cx);
                    }
                });
            }
        }
        let editing = kept.read(cx).editing;
        // At rest it shows the page's address; editing, what was typed, or the full address.
        let shown: SharedString = if editing {
            kept.read(cx).typed.clone().unwrap_or(props.full.clone())
        } else {
            props.address.clone()
        };
        if !focused && input.read(cx).value() != shown {
            input.update(cx, |input, cx| input.set_value(shown.clone(), window, cx));
        }
        if kept.read(cx).subscription.is_none() {
            let state = kept.clone();
            let subscription =
                window.subscribe(&input, cx, move |input, event, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {}
                    InputEvent::Change => {
                        let value = input.read(cx).value();
                        state.update(cx, |kept, _| {
                            if kept.editing {
                                kept.typed = Some(value);
                            }
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        let (value, on) = {
                            let kept = state.read(cx);
                            (
                                kept.typed.clone().unwrap_or(kept.full.clone()),
                                kept.on_navigate.clone(),
                            )
                        };
                        let value = SharedString::from(value.trim().to_string());
                        if let (false, Some(on)) = (value.is_empty(), on) {
                            on(value, window, cx);
                        }
                        state.update(cx, |kept, _| {
                            kept.typed = None;
                            kept.editing = false;
                        });
                        window.blur(cx);
                        window.refresh();
                    }
                });
            kept.update(cx, |kept, _| kept.subscription = Some(subscription));
        }
        let editing = kept.read(cx).editing;

        // The bar.
        let tipped = |button: IconButton, name: &'static str, window: &mut Window, cx: &mut App| {
            button.tipped((id.clone(), name), window, cx)
        };
        let back = {
            let on = act(&self.on_back);
            tipped(
                IconButton::new((id.clone(), "back"), IconName::ChevronL, t.back)
                    .size(IconButtonSize::Small)
                    .disabled(!props.can_back)
                    .on_click(move |_, window, cx| on(window, cx)),
                "back-tip",
                window,
                cx,
            )
        };
        let forward = {
            let on = act(&self.on_forward);
            tipped(
                IconButton::new((id.clone(), "forward"), IconName::Chevron, t.forward)
                    .size(IconButtonSize::Small)
                    .disabled(!props.can_forward)
                    .on_click(move |_, window, cx| on(window, cx)),
                "forward-tip",
                window,
                cx,
            )
        };
        let stop_or_reload = match (props.loading, self.on_stop.clone()) {
            (true, Some(stop)) => tipped(
                IconButton::new((id.clone(), "stop"), IconName::Close, t.stop)
                    .size(IconButtonSize::Small)
                    .on_click(move |_, window, cx| stop(window, cx)),
                "stop-tip",
                window,
                cx,
            ),
            _ => {
                let on = act(&self.on_reload);
                tipped(
                    IconButton::new((id.clone(), "reload"), IconName::Reload, t.reload)
                        .size(IconButtonSize::Small)
                        .on_click(move |_, window, cx| on(window, cx)),
                    "reload-tip",
                    window,
                    cx,
                )
            }
        };

        let facts = {
            let change = self.on_change_keep.clone().map(|change| {
                LinkButton::new((id.clone(), "change"), t.change)
                    .on_click(move |_, window, cx| change(window, cx))
            });
            let clear = {
                let on = act(&self.on_clear);
                LinkButton::new((id.clone(), "clear"), t.clear)
                    .on_click(move |_, window, cx| on(window, cx))
            };
            let item = |name: &'static str| {
                El::new()
                    .tag("li")
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("fact-{name}"))))
                        .role(Role::ListItem))
                    .observed()
            };
            el(&STYLES, "facts")
                .child(
                    el(&STYLES, "factsTitle").tag("strong").text(
                        (props.session_title.clone()).unwrap_or_else(|| t.session_title.into()),
                    ),
                )
                .child(
                    El::new()
                        .tag("ul")
                        .on(div().id((id.clone(), "facts")).role(Role::List))
                        .observed()
                        .child(item("apart").text(
                            (props.session_apart.clone()).unwrap_or_else(|| t.session_apart.into()),
                        ))
                        .child({
                            let li =
                                item("kept").text(SharedString::from(t.session_kept(&props.keep)));
                            match change {
                                Some(change) => li.text(" ").inline(change),
                                None => li.text(" "),
                            }
                        })
                        .child(item("never").text(t.session_never))
                        .child(item("sign-ins").text(t.session_sign_ins)),
                )
                .child(el(&STYLES, "factsActions").inline(clear))
        };
        let session = Popover::new(
            (id.clone(), "session"),
            dressed_icon(
                IconButton::new((id.clone(), "session-button"), IconName::Session, t.session)
                    .size(IconButtonSize::Small),
                "session",
            ),
            t.session,
        )
        .width(300.)
        .placement(Placement::Below)
        .align(Align::Start)
        .child(facts.into_any_element());

        // At rest, a long address ends in "…", as the web's field cuts one: the input scrolls its words instead, so it is
        // there unseen, for the press that starts editing.
        let rests = !focused && !shown.is_empty();
        let field = el(&STYLES, "field")
            .tag("input")
            .when(rests, |field| field.style("position", "relative"))
            .attr("placeholder", t.address)
            .attr("spellcheck", "false")
            .attr("data-own-escape", "")
            .on(div()
                .id((id.clone(), "address"))
                .role(Role::TextInput)
                .track_focus(&handle)
                .aria_label(t.address)
                .aria_placeholder(t.address)
                .aria_value(shown.clone()))
            .observed()
            .element(
                div()
                    .size_full()
                    .when(rests, |input| input.opacity(0.))
                    .child(LineInput::new(&input).spell_check(false)),
            )
            .when(rests, |field| {
                let words = El::new()
                    .tag("span")
                    .style("width", "100%")
                    .style("padding", "0 4px")
                    .style("overflow", "hidden")
                    .style("white-space", "nowrap")
                    .style("text-overflow", "ellipsis")
                    .text(shown.clone());
                let at_rest = El::new()
                    .tag("span")
                    .style("position", "absolute")
                    .style("inset", "0")
                    .style("display", "flex")
                    .style("align-items", "center");
                field.child(at_rest.child(words).when_some(
                    althar_kit::observe::whole_text(shown.clone()),
                    |line, whole| line.element(whole),
                ))
            });
        let address = el(
            &STYLES,
            if editing {
                "address editing"
            } else {
                "address"
            },
        )
        .tag("form")
        .on(div()
            .id((id.clone(), "form"))
            .role(Role::Form)
            // Its own Escape: it puts the address back and leaves, without closing the panel.
            .on_key_down({
                let kept = kept.clone();
                let input = input.clone();
                move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key != "escape"
                        || event.keystroke.modifiers.modified()
                        || !input.read(cx).focus_handle(cx).is_focused(window)
                    {
                        return;
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    kept.update(cx, |kept, _| {
                        kept.typed = None;
                        kept.editing = false;
                    });
                    window.blur(cx);
                    window.refresh();
                }
            }))
        .observed()
        .element(session)
        .child(field);

        let bar = el(&STYLES, "bar")
            .child(
                el(&STYLES, "moves")
                    .tag("span")
                    .element(back)
                    .element(forward)
                    .element(stop_or_reload),
            )
            .child(address);

        // The actions.
        let chosen = props
            .viewports
            .iter()
            .find(|one| one.value == props.viewport);
        let fits = props
            .viewports
            .first()
            .is_some_and(|one| one.value == props.viewport);
        let trigger = if fits {
            dressed_icon(
                IconButton::new(
                    (id.clone(), "viewport-button"),
                    IconName::Viewport,
                    t.viewport,
                )
                .size(IconButtonSize::Small),
                "",
            )
        } else {
            let name = t.viewport_chosen(
                t.viewport,
                chosen.map(|one| one.label.as_ref()).unwrap_or(""),
            );
            let words: SharedString = chosen
                .map(|one| one.hint.clone().unwrap_or(one.label.clone()))
                .unwrap_or_default();
            dressed_button(
                Button::new((id.clone(), "viewport-button"), words)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .icon(IconName::Viewport)
                    .aria_label(name),
                "viewport",
                None,
            )
        };
        let mut group = MenuRadioGroup::new(t.viewport, props.viewport.clone());
        if let Some(on) = self.on_viewport.clone() {
            group = group.on_change(move |value, window, cx| on(value, window, cx));
        }
        for one in &props.viewports {
            let mut item = MenuRadioItem::new(one.value.clone(), one.label.clone());
            if let Some(hint) = &one.hint {
                item = item.hint(hint.clone());
            }
            group = group.child(item);
        }
        let menu = Menu::new((id.clone(), "viewport"), trigger, t.viewport)
            .placement(Placement::Below)
            .align(Align::End)
            .child(group);
        let mut actions: Vec<AnyElement> = vec![menu.into_any_element()];
        if let Some(comment) = self.on_comment.clone() {
            let button = Button::new((id.clone(), "comment"), t.comment)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .icon(IconName::Comment)
                .pressed(props.pointing)
                // The class is the button's own, as `className` gives it: `.comment > span` hides its words in a
                // narrow panel.
                .class(&STYLES, "comment")
                .on_click(move |_, window, cx| comment(window, cx));
            let mut tip = Tooltip::new(
                (id.clone(), "comment-tip"),
                dressed_button(button, "", None),
                t.comment,
            )
            .placement(Placement::Above);
            if let Some(key) = props.comment_key.clone() {
                tip = tip.kbd(key);
            }
            actions.push(tip.into_any_element());
        }
        if let Some(outside) = self.on_outside.clone() {
            actions.push(
                IconButton::new((id.clone(), "outside"), IconName::External, t.outside)
                    .size(IconButtonSize::Small)
                    .tooltip_align(Align::End)
                    .on_click(move |_, window, cx| outside(window, cx))
                    .tipped((id.clone(), "outside-tip"), window, cx)
                    .into_any_element(),
            );
        }
        if let (Some(docked), Some(dock)) = (props.docked, self.on_dock.clone()) {
            let (icon, label) = match docked {
                Docked::Beside => (IconName::Tab, SharedString::from(t.tab)),
                Docked::Tab => (
                    IconName::Beside,
                    (props.beside_label.clone()).unwrap_or_else(|| t.beside.into()),
                ),
            };
            actions.push(
                IconButton::new((id.clone(), "dock"), icon, label)
                    .size(IconButtonSize::Small)
                    .tooltip_align(Align::End)
                    .on_click(move |_, window, cx| dock(window, cx))
                    .tipped((id.clone(), "dock-tip"), window, cx)
                    .into_any_element(),
            );
        }
        let close = act(&self.on_close);
        let close_button = IconButton::new((id.clone(), "close"), IconName::Close, t.close)
            .kbd(side.close_key)
            .tooltip(Some(Placement::Below))
            .size(IconButtonSize::Small)
            .on_click({
                let close = close.clone();
                move |_, window, cx| close(window, cx)
            })
            .tipped((id.clone(), "close-tip"), window, cx);

        let head = el(&SIDE, "head").class(&STYLES, "head").child(bar).child(
            el(&SIDE, "actions")
                .tag("span")
                .children(actions.into_iter().map(|action| El::new().element(action)))
                .element(close_button),
        );

        let mut panel = el(&SIDE, "panel")
            .class(&STYLES, "panel")
            .tag("aside")
            // A container is measured by its id, for `@container (max-width: 470px)`.
            .id((id.clone(), "container"))
            .refine(&self.style)
            .on(div()
                .id(id.clone())
                .role(Role::Complementary)
                .aria_label(t.label)
                .track_focus(&focus)
                // Last: a menu or a form inside takes its own Escape first and marks it handled; one the panel
                // opened over the window closes itself alone, its Escape taken before it gets here.
                .on_key_down({
                    let focus = focus.clone();
                    move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key != "escape"
                            || event.keystroke.modifiers.modified()
                            || window.default_prevented()
                            || !focus.contains_focused(window, cx)
                        {
                            return;
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        close(window, cx);
                    }
                }))
            .observed()
            .child(head);
        if let Some(line) = self.line {
            panel = panel.element(line);
        }
        let mut page = el(&STYLES, "page");
        for child in self.children {
            page = page.element(child);
        }
        panel = panel.child(page);
        panel
    }
}

/// Something the person can do about what the line says.
pub struct PageLineAction {
    pub label: SharedString,
    pub on_action: Act,
}

/// The one quiet line under the bar: an address refused, a sign-in sent out, a permission refused, a download offered,
/// a run stopped.
#[derive(IntoElement)]
pub struct PageLine {
    id: ElementId,
    icon: IconName,
    words: SharedString,
    actions: Vec<PageLineAction>,
    on_dismiss: Option<Act>,
}

impl PageLine {
    pub fn new(
        id: impl Into<ElementId>,
        icon: IconName,
        words: impl Into<SharedString>,
    ) -> PageLine {
        PageLine {
            id: id.into(),
            icon,
            words: words.into(),
            actions: Vec::new(),
            on_dismiss: None,
        }
    }

    /// What the person can do about it, as a link after the words; or a few, in the order they're likeliest to help.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> PageLine {
        self.actions.push(PageLineAction {
            label: label.into(),
            on_action: Rc::new(on),
        });
        self
    }

    /// Takes the line away.
    pub fn on_dismiss(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PageLine {
        self.on_dismiss = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for PageLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.browser.page_line;
        let id = self.id;
        let mut line = el(&STYLES, "line")
            .tag("output")
            .on(div().id(id.clone()).role(Role::Status))
            .observed()
            .finish(|host| {
                host.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(
                el(&STYLES, "lineIcon")
                    .tag("svg")
                    .styling(Icon::new(self.icon).size(13.)),
            )
            .child(el(&STYLES, "lineWords").tag("span").text(self.words));
        for (at, action) in self.actions.into_iter().enumerate() {
            let on = action.on_action;
            line = line.element(
                LinkButton::new((id.clone(), format!("action-{at}")), action.label)
                    .on_click(move |_, window, cx| on(window, cx)),
            );
        }
        if let Some(dismiss) = self.on_dismiss {
            line = line.child(
                el(&STYLES, "lineDismiss").styling(
                    IconButton::new((id.clone(), "dismiss"), IconName::Close, t.dismiss)
                        .size(IconButtonSize::Small)
                        .on_click(move |_, window, cx| dismiss(window, cx))
                        .tipped((id.clone(), "dismiss-tip"), window, cx),
                ),
            );
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use althar_kit::{
        foundations::IconName,
        primitives::{Button, Popover, SidePanel},
    };
    use gpui_kit::{
        AnyElement, IntoElement, ParentElement as _, Role, Styled as _, VisualTestContext,
    };

    use super::{Docked, PageLine, PagePanel, PagePanelProps, PageViewportOption};
    use crate::{
        harness::{after, app, click, frame, keys, nodes, open},
        page_frame::{PageFrame, PageFrameProps},
    };

    type Log = Rc<RefCell<Vec<String>>>;

    /// What a test changes between frames.
    #[derive(Clone)]
    struct Setting {
        address: &'static str,
        full: &'static str,
        loading: bool,
        viewport: &'static str,
        pointing: bool,
        docked: Option<Docked>,
        host_gives: bool,
        stop: bool,
        asks: Rc<std::cell::Cell<bool>>,
    }

    impl Default for Setting {
        fn default() -> Setting {
            Setting {
                address: "localhost:5173/refunds",
                full: "http://localhost:5173/refunds",
                loading: false,
                viewport: "fit",
                pointing: false,
                docked: None,
                host_gives: false,
                stop: false,
                asks: Rc::default(),
            }
        }
    }

    fn viewports() -> Vec<PageViewportOption> {
        vec![
            PageViewportOption {
                value: "fit".into(),
                label: "Fit the panel".into(),
                hint: None,
            },
            PageViewportOption {
                value: "phone".into(),
                label: "Phone".into(),
                hint: Some("390 × 844".into()),
            },
        ]
    }

    fn panel(setting: &Setting, log: &Log) -> AnyElement {
        let on = |name: &'static str| {
            let log = log.clone();
            move |_: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
                log.borrow_mut().push(name.into())
            }
        };
        let mut panel = PagePanel::new(
            "panel",
            PagePanelProps {
                address: setting.address.into(),
                full: setting.full.into(),
                loading: setting.loading,
                can_back: false,
                can_forward: false,
                keep: "until the task is done".into(),
                viewport: setting.viewport.into(),
                viewports: viewports(),
                pointing: setting.pointing,
                comment_key: None,
                docked: setting.docked,
                session_title: None,
                session_apart: None,
                beside_label: None,
            },
        )
        .asks_address(setting.asks.clone())
        .on_back(on("back"))
        .on_forward(on("forward"))
        .on_reload(on("reload"))
        .on_clear(on("clear"))
        .on_close(on("close"))
        .on_navigate({
            let log = log.clone();
            move |typed, _, _| log.borrow_mut().push(format!("navigate {typed}"))
        })
        .child(PageFrame::new(PageFrameProps::default()));
        if setting.stop {
            panel = panel.on_stop(on("stop"));
        }
        if setting.host_gives {
            panel = panel
                .on_comment(on("comment"))
                .on_outside(on("outside"))
                .on_dock(on("dock"));
        }
        panel.into_any_element()
    }

    /// A window with the panel in `setting`, which the test may change between frames.
    fn shown<'a>(
        setting: &Rc<RefCell<Setting>>,
        log: &Log,
        app: &'a mut gpui_kit::TestAppContext,
    ) -> &'a mut VisualTestContext {
        let (setting, log) = (setting.clone(), log.clone());
        open(app, move |_, _| {
            // The window the page's panel is given, 640 by 700.
            gpui_kit::div()
                .w(gpui_kit::px(640.))
                .h(gpui_kit::px(700.))
                .child(panel(&setting.borrow(), &log))
                .into_any_element()
        })
    }

    fn named(
        role: Role,
        name: &str,
        cx: &mut VisualTestContext,
    ) -> Option<althar_kit::observe::Node> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
    }

    fn button(name: &str, cx: &mut VisualTestContext) -> Option<althar_kit::observe::Node> {
        named(Role::Button, name, cx)
    }

    fn address(cx: &mut VisualTestContext) -> althar_kit::observe::Node {
        named(Role::TextInput, "Address", cx).expect("the address field")
    }

    fn value(cx: &mut VisualTestContext) -> String {
        address(cx).node.value().unwrap_or_default().to_string()
    }

    fn focus_address(cx: &mut VisualTestContext) {
        click(address(cx).bounds.center(), cx);
        for _ in 0..3 {
            cx.run_until_parked();
            frame(cx);
        }
    }

    fn blur(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.blur(cx));
        frame(cx);
    }

    fn type_in(text: &str, cx: &mut VisualTestContext) {
        cx.simulate_input(text);
        frame(cx);
    }

    #[test]
    fn shows_the_full_address_as_it_is_focused_selected_so_what_is_typed_takes_its_place() {
        let (setting, log) = (Rc::new(RefCell::new(Setting::default())), Log::default());
        let mut app = app();
        let cx = shown(&setting, &log, &mut app);
        assert_eq!(value(cx), "localhost:5173/refunds");
        focus_address(cx);
        assert_eq!(value(cx), "http://localhost:5173/refunds");
        type_in("file:///etc/hosts", cx);
        assert_eq!(value(cx), "file:///etc/hosts");
        keys("enter", cx);
        assert_eq!(
            *log.borrow(),
            vec!["navigate file:///etc/hosts".to_string()]
        );
    }

    #[test]
    fn its_address_has_the_keys_once_asked_for_and_is_not_asked_for_again() {
        let (setting, log) = (Rc::new(RefCell::new(Setting::default())), Log::default());
        let mut app = app();
        let cx = shown(&setting, &log, &mut app);
        setting.borrow().asks.set(true);
        for _ in 0..2 {
            frame(cx);
            cx.run_until_parked();
        }
        frame(cx);
        assert_eq!(value(cx), "http://localhost:5173/refunds");
        type_in("localhost:3000", cx);
        assert_eq!(value(cx), "localhost:3000");
        blur(cx);
        assert_eq!(value(cx), "localhost:5173/refunds");
    }

    #[test]
    fn keeps_what_was_typed_as_focus_leaves_and_comes_back_until_it_is_sent_put_back_or_the_page_goes_elsewhere()
     {
        let (setting, log) = (Rc::new(RefCell::new(Setting::default())), Log::default());
        let mut app = app();
        let cx = shown(&setting, &log, &mut app);
        // Focus goes as another window or a menu closing takes it, and comes back: what was typed is there, typed on
        // from its end.
        focus_address(cx);
        type_in("file:///etc", cx);
        blur(cx);
        assert_eq!(value(cx), "localhost:5173/refunds");
        focus_address(cx);
        assert_eq!(value(cx), "file:///etc");
        type_in("/hosts", cx);
        keys("enter", cx);
        assert_eq!(
            *log.borrow(),
            vec!["navigate file:///etc/hosts".to_string()]
        );
        // Sent, it is gone: focused again, the field has the page's address, whole.
        focus_address(cx);
        assert_eq!(value(cx), "http://localhost:5173/refunds");
        // Put back with Escape, it is gone too.
        type_in("althar.ai", cx);
        keys("escape", cx);
        focus_address(cx);
        assert_eq!(value(cx), "http://localhost:5173/refunds");
        // The page going elsewhere as the field has focus keeps it; going elsewhere as it hasn't takes it.
        type_in("example.com", cx);
        *setting.borrow_mut() = Setting {
            address: "localhost:5173/orders",
            full: "http://localhost:5173/orders",
            ..Setting::default()
        };
        frame(cx);
        assert_eq!(value(cx), "example.com");
        blur(cx);
        focus_address(cx);
        assert_eq!(value(cx), "example.com");
        blur(cx);
        *setting.borrow_mut() = Setting {
            address: "localhost:5173/receipts",
            full: "http://localhost:5173/receipts",
            ..Setting::default()
        };
        frame(cx);
        focus_address(cx);
        assert_eq!(value(cx), "http://localhost:5173/receipts");
    }

    #[test]
    fn puts_the_address_back_on_escape_without_closing_the_panel() {
        let (setting, log) = (Rc::new(RefCell::new(Setting::default())), Log::default());
        let mut app = app();
        let cx = shown(&setting, &log, &mut app);
        focus_address(cx);
        type_in("althar.ai", cx);
        keys("escape", cx);
        assert_eq!(value(cx), "localhost:5173/refunds");
        assert!(
            log.borrow().is_empty(),
            "nothing was sent or closed: {:?}",
            log.borrow()
        );
    }

    #[test]
    fn offers_comment_the_persons_browser_and_a_tab_only_where_the_host_gives_them_reload_becomes_stop_while_loading()
     {
        let setting = Rc::new(RefCell::new(Setting {
            loading: true,
            stop: true,
            ..Setting::default()
        }));
        let log = Log::default();
        let mut app = app();
        let cx = shown(&setting, &log, &mut app);
        assert!(button("Comment", cx).is_none());
        assert!(button("Open in your browser", cx).is_none());
        assert!(button("Open as a tab", cx).is_none());
        assert!(button("Stop loading", cx).is_some());
        assert!(button("Reload", cx).is_none());
    }

    /// PagePanel.module.css' `@container (max-width: 470px)`: the story `Narrow`.
    #[test]
    fn in_a_narrow_panel_comment_keeps_its_glyph_alone() {
        let setting = Setting {
            host_gives: true,
            ..Setting::default()
        };
        let log = Log::default();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            gpui_kit::div()
                .w(gpui_kit::px(420.))
                .h(gpui_kit::px(700.))
                .child(panel(&setting, &log))
                .into_any_element()
        });
        // A container's queries hold from the frame after it is measured.
        for _ in 0..3 {
            frame(cx);
        }
        let comment = button("Comment", cx).expect("Comment, still named");
        assert_eq!(comment.bounds.size.width, gpui_kit::px(24.));
    }

    #[test]
    fn says_the_size_on_viewport_where_it_isnt_the_panels_own() {
        let setting = Rc::new(RefCell::new(Setting {
            viewport: "phone",
            pointing: true,
            docked: Some(Docked::Tab),
            host_gives: true,
            ..Setting::default()
        }));
        let log = Log::default();
        let mut app = app();
        let cx = shown(&setting, &log, &mut app);
        assert!(
            button("Viewport: Phone", cx).is_some(),
            "Viewport says what is chosen"
        );
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted: Vec<String> = cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        });
        assert!(
            painted.iter().any(|text| text == "390 × 844"),
            "its words are the size"
        );
        assert!(button("Comment", cx).is_some());
        assert!(button("Back beside the conversation", cx).is_some());
        assert!(button("Open as a tab", cx).is_none());
    }

    #[test]
    fn offers_what_helps_after_its_words_one_or_a_few_each_doing_its_own() {
        let log = Log::default();
        let mut app = app();
        let line_log = log.clone();
        let cx = open(&mut app, move |_, _| {
            let (reload, ask) = (line_log.clone(), line_log.clone());
            PageLine::new("line", IconName::Offline, "localhost:3000 didn’t answer.")
                .action("Reload", move |_, _| {
                    reload.borrow_mut().push("reload".into())
                })
                .action("Ask the lead to start it", move |_, _| {
                    ask.borrow_mut().push("ask".into())
                })
                .on_dismiss(|_, _| {})
                .into_any_element()
        });
        let press = |name: &str, cx: &mut VisualTestContext| {
            let at = button(name, cx)
                .unwrap_or_else(|| panic!("a button named {name}"))
                .bounds
                .center();
            click(at, cx);
        };
        press("Ask the lead to start it", cx);
        assert_eq!(*log.borrow(), vec!["ask".to_string()]);
        press("Reload", cx);
        assert_eq!(*log.borrow(), vec!["ask".to_string(), "reload".to_string()]);
    }

    #[test]
    fn a_side_panels_escape_closes_what_the_panel_opened_over_the_window_alone_and_the_panel_only_from_inside_it()
     {
        let closed = Log::default();
        let mut app = app();
        let on_close = closed.clone();
        let cx = open(&mut app, move |_, _| {
            let on_close = on_close.clone();
            SidePanel::new("side", "Page", move |_, _| {
                on_close.borrow_mut().push("close".into())
            })
            .child(
                Popover::new("pop", Button::new("session", "Session"), "Its own session")
                    .child(Button::new("inside", "Inside")),
            )
            .into_any_element()
        });
        click(
            button("Session", cx).expect("the trigger").bounds.center(),
            cx,
        );
        assert!(button("Inside", cx).is_some(), "the popover opened");
        keys("escape", cx);
        after(Duration::from_millis(500), cx);
        assert!(button("Inside", cx).is_none(), "Escape closed the popover");
        assert!(closed.borrow().is_empty(), "and not the panel");
        click(
            button("Session", cx).expect("the trigger").bounds.center(),
            cx,
        );
        keys("escape", cx);
        keys("escape", cx);
        assert_eq!(
            *closed.borrow(),
            vec!["close".to_string()],
            "the panel, from inside it"
        );
    }
}
