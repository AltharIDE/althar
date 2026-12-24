//! `setup/RepositoryPick`: a project's repositories, picked: first a folder chosen from anywhere, then the
//! repositories found where people keep code, each ticked in or left out. A field over them finds one by its name or
//! where it is, as it is typed. The keyboard goes with it: typing finds, ↓ and ↑ walk from the field down the rows and
//! back, Return ticks the row it is on, or from the field the first one found. A row's whole width is its checkbox,
//! with its name, where it is, and what else tells it apart. While they are still being looked for, it says so; where
//! none were found, or none match, it says that too.
//!
//! The field is gpui-base's input on the module's `.find input`, as the project switcher's is. On a row, typing a
//! character moves focus to the field (the web's browser then types it there; GPUI has no key to replay).

use std::{cell::Cell, panic::Location, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::fieldset_disabled,
    control::focus_handle,
    css::{El, Module, State, el},
    dom::focus_quietly,
    forced::{self, Kind},
    foundations::{Icon, IconName, device::device, mod_key},
    observe::Observe as _,
    primitives::{Button, ButtonSize, LineInput, Path, Pressable, after_frame, spoken_path},
    theme::colour,
};
use althar_words::{types::RepositoryPickText, words};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Element, ElementId, FocusHandle, Focusable as _,
    GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement, LayoutId,
    ParentElement as _, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Subscription, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div, point,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/RepositoryPick/RepositoryPick.module.css");

/// A repository that could be in the project, as the list shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryChoice {
    pub id: SharedString,
    pub name: SharedString,
    /// Where it is, as the person knows the place: ~/Projects/kestrel.
    #[serde(rename = "where")]
    pub place: SharedString,
    /// What else says which one it is: its branch and when it was last worked on, or that it was just added.
    pub facts: Option<SharedString>,
}

/// The words a consumer says in place of the kit's (`text`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryPickSaid {
    pub label: Option<SharedString>,
    pub searching: Option<SharedString>,
    pub none: Option<SharedString>,
    pub find: Option<SharedString>,
}

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryPickProps {
    /// The repositories found, and any added; none while they are still being looked for.
    pub repositories: Option<Vec<RepositoryChoice>>,
    /// The repositories ticked, by id.
    pub picked: Vec<SharedString>,
    pub text: RepositoryPickSaid,
}

/// The kit's words, with this device named and the chord for a folder.
pub fn repository_pick_text() -> RepositoryPickText {
    words()
        .kit
        .setup
        .repository_pick(device().this, &mod_key("N"))
}

/// Whether a repository is found by what was typed: every word in its name or where it is, in any case.
pub fn matches(repository: &RepositoryChoice, typed: &str) -> bool {
    let said = format!("{} {}", repository.name, repository.place).to_lowercase();
    typed
        .to_lowercase()
        .split_whitespace()
        .all(|word| said.contains(word))
}

type Pick = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Add = Rc<dyn Fn(&mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the field's one subscription does now: Return in it ticks the first found.
#[derive(Default)]
struct Listening {
    enter: Option<Then>,
    subscription: Option<Subscription>,
}

/// A project's repositories, to find and tick.
#[derive(IntoElement)]
pub struct RepositoryPick {
    id: ElementId,
    props: RepositoryPickProps,
    on_pick: Option<Pick>,
    on_add: Option<Add>,
    focus_when: Option<Rc<Cell<bool>>>,
    style: StyleRefinement,
}

impl RepositoryPick {
    pub fn new(id: impl Into<ElementId>) -> RepositoryPick {
        RepositoryPick {
            id: id.into(),
            props: RepositoryPickProps::default(),
            on_pick: None,
            on_add: None,
            focus_when: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: RepositoryPickProps) -> RepositoryPick {
        self.props = props;
        self
    }

    /// Ticks a repository, or unticks it.
    pub fn on_pick(
        mut self,
        on_pick: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryPick {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }

    /// Asks for a folder to add; without it, only those found are offered.
    pub fn on_add(mut self, on_add: impl Fn(&mut Window, &mut App) + 'static) -> RepositoryPick {
        self.on_add = Some(Rc::new(on_add));
        self
    }

    /// Focus goes into its field as it is next drawn after `asked` is set, where there is anything to find; drawing it
    /// puts `asked` back.
    pub fn focus_when(mut self, asked: Rc<Cell<bool>>) -> RepositoryPick {
        self.focus_when = Some(asked);
        self
    }
}

impl Styled for RepositoryPick {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for RepositoryPick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let kit = repository_pick_text();
        let said = self.props.text;
        let label = said.label.unwrap_or_else(|| kit.label.clone().into());
        let searching = said
            .searching
            .unwrap_or_else(|| kit.searching.clone().into());
        let none = said.none.unwrap_or_else(|| kit.none.clone().into());
        let find_words: SharedString = said.find.unwrap_or_else(|| kit.find.clone().into());
        let repositories = self.props.repositories;
        let picked = self.props.picked;
        let on_pick = self.on_pick;

        // The field, kept across frames.
        let find = window.use_keyed_state((id.clone(), "find"), cx, |window, cx| {
            InputState::new(window, cx).placeholder(find_words.clone())
        });
        let theme = cx.theme().tokens;
        let disabled = repositories.as_ref().is_none_or(|found| found.is_empty());
        find.update(cx, |input, cx| {
            input.set_editor_style(InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                ..InputEditorStyle::default()
            });
            input.set_disabled(disabled, cx);
        });
        let typed: SharedString = find.read(cx).value();
        let field_focus: FocusHandle = find.read(cx).focus_handle(cx);
        if self.focus_when.is_some_and(|asked| asked.take()) && !disabled {
            let field = field_focus.clone();
            after_frame(window, cx, move |window, cx| {
                focus_quietly(&field, None, window, cx);
            });
        }
        let shown: Vec<&RepositoryChoice> = repositories
            .iter()
            .flatten()
            .filter(|one| matches(one, &typed))
            .collect();

        // Return in the field ticks the first found, when something is typed.
        let listening =
            window.use_keyed_state((id.clone(), "listening"), cx, |_, _| Listening::default());
        let first = shown.first().map(|one| one.id.clone());
        let enter: Option<Then> = match (&on_pick, first, typed.trim().is_empty()) {
            (Some(on_pick), Some(first), false) => {
                let on_pick = on_pick.clone();
                Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                    on_pick(&first, window, cx)
                }))
            }
            _ => None,
        };
        listening.update(cx, |listening, _| listening.enter = enter);
        if listening.read(cx).subscription.is_none() {
            let weak = listening.downgrade();
            let subscription =
                window.subscribe(&find, cx, move |_, event, window, cx| match event {
                    InputEvent::Change => window.refresh(),
                    InputEvent::PressEnter { .. } => {
                        let enter = weak
                            .upgrade()
                            .and_then(|listening| listening.read(cx).enter.clone());
                        if let Some(enter) = enter {
                            enter(window, cx);
                        }
                    }
                    _ => {}
                });
            listening.update(cx, |listening, _| {
                listening.subscription = Some(subscription)
            });
        }

        // Each shown row's box, its focus kept by its id, so the arrows can walk them.
        let box_ids: Vec<ElementId> = shown
            .iter()
            .map(|one| ElementId::from((id.clone(), format!("box-{}", one.id))))
            .collect();
        let handles: Rc<Vec<FocusHandle>> = Rc::new(
            box_ids
                .iter()
                .map(|box_id| focus_handle(box_id, window, cx))
                .collect(),
        );

        let mut pick = el(&STYLES, "pick")
            .on(div().id(id.clone()))
            .refine(&self.style);

        if let Some(on_add) = self.on_add {
            let mut button = Button::new((id.clone(), "add"), kit.add.title.clone())
                .size(ButtonSize::Small)
                .icon(IconName::Folder)
                .kbd(kit.add.kbd.clone())
                .on_click(move |_: &ClickEvent, window, cx| on_add(window, cx));
            button = button.aria_label(format!("{} {}", kit.add.title, kit.add.kbd));
            pick = pick.child(
                el(&STYLES, "choose")
                    .element(button)
                    .child(el(&STYLES, "note").tag("span").text(kit.add.note.clone())),
            );
        }

        // The field: the search mark, and the input as the module's `.find input`.
        let focused = field_focus.contains_focused(window, cx);
        let escape = find.clone();
        let walk = handles.clone();
        let label_focus = field_focus.clone();
        let field_host = div()
            .id((id.clone(), "searchbox"))
            .role(Role::SearchInput)
            .aria_label(find_words.clone())
            .when(!typed.is_empty(), |field| field.aria_value(typed.clone()))
            .when(!find_words.is_empty(), |field| {
                field.aria_placeholder(find_words.clone())
            })
            .flex()
            .items_center()
            .flex_1()
            .min_w(px(0.))
            .track_focus(&field_focus)
            .capture_key_down(
                move |event, window, cx| match event.keystroke.key.as_str() {
                    "down" => {
                        if let Some(row) = walk.first() {
                            window.focus(row, cx);
                            cx.stop_propagation();
                        }
                    }
                    "escape" if !escape.read(cx).value().is_empty() => {
                        escape.update(cx, |input, cx| input.set_value("", window, cx));
                        window.refresh();
                        cx.stop_propagation();
                    }
                    _ => {}
                },
            );
        pick = pick.child(
            el(&STYLES, "find")
                .tag("label")
                .state(State::FocusWithin, focused)
                .on(div()
                    .id((id.clone(), "find-label"))
                    .on_click(move |_, window, cx| window.focus(&label_focus, cx)))
                .child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Search).size(14.)),
                )
                .child(
                    el_input(disabled)
                        .on(field_host)
                        .finish(move |host| {
                            host.aria(Aria {
                                disabled,
                                ..Aria::default()
                            })
                            .observe()
                            .into_any_element()
                        })
                        .element(on_a_whole_pixel(if disabled {
                            // A disabled input is its placeholder, undimmed, as the web draws it.
                            div()
                                .flex()
                                .items_center()
                                .h_full()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_color(colour(theme.t_3))
                                .child(find_words.clone())
                                .into_any_element()
                        } else {
                            LineInput::new(&find).spell_check(false).into_any_element()
                        })),
                ),
        );

        match &repositories {
            None => {
                pick = pick.child(
                    el(&STYLES, "quiet")
                        .tag("p")
                        .attr("aria-busy", "true")
                        .text(searching),
                );
            }
            Some(found) => {
                let mut rows: Vec<El> = Vec::new();
                for (at, one) in shown.iter().enumerate() {
                    rows.push(RepositoryPick::row_of(
                        &id,
                        one,
                        at,
                        picked.contains(&one.id),
                        &box_ids[at],
                        &handles,
                        &field_focus,
                        on_pick.clone(),
                        window,
                        cx,
                    ));
                }
                if found.is_empty() {
                    rows.push(quiet_row(&id, "none", none));
                } else if shown.is_empty() {
                    rows.push(quiet_row(&id, "no-match", kit.no_match(typed.trim())));
                }
                pick = pick.child(
                    el(&STYLES, "list")
                        .tag("ul")
                        .on(div()
                            .id((id.clone(), "list"))
                            .role(Role::List)
                            .aria_label(label))
                        .observed()
                        .children(rows),
                );
            }
        }
        pick
    }
}

/// What is typed in, set from a whole pixel down, a half up: Chromium snaps where a field's words scroll before it
/// sets them, so in a box between pixels they are a pixel lower than rounding where they end up would put them.
fn on_a_whole_pixel(input: impl IntoElement) -> AnyElement {
    Snapped(input.into_any_element()).into_any_element()
}

/// Its child, moved down or up to the nearest whole pixel before anything in it is placed.
struct Snapped(AnyElement);

impl Element for Snapped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let y = f32::from(bounds.origin.y);
        let down = point(px(0.), px((y + 0.5).floor() - y));
        // Not by `with_element_offset`, which moves by whole pixels alone.
        let offset = window.element_offset() + down;
        window.with_absolute_element_offset(offset, |window| self.0.prepaint(window, cx));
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
        self.0.paint(window, cx);
    }
}

/// The search field's `<input type="search">`, disabled where there is nothing to find.
fn el_input(disabled: bool) -> El {
    El::new()
        .tag("input")
        .attr("type", "search")
        .disabled(disabled)
}

/// A line that says there is nothing to show.
fn quiet_row(id: &ElementId, key: &str, words: impl Into<SharedString>) -> El {
    el(&STYLES, "quiet")
        .tag("li")
        .on(div()
            .id(ElementId::from((id.clone(), format!("row-{key}"))))
            .role(Role::ListItem))
        .observed()
        .text(words)
}

impl RepositoryPick {
    /// One found, as a row: its whole width its checkbox.
    #[allow(clippy::too_many_arguments)]
    fn row_of(
        id: &ElementId,
        one: &RepositoryChoice,
        at: usize,
        on: bool,
        box_id: &ElementId,
        handles: &Rc<Vec<FocusHandle>>,
        field: &FocusHandle,
        on_pick: Option<Pick>,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let key = one.id.clone();
        // How many folders of its path gave way, which its name says as the web's does.
        let out = window
            .use_keyed_state((box_id.clone(), "out"), cx, |_, _| {
                Rc::new(Cell::new(0_usize))
            })
            .read(cx)
            .clone();
        let spoken = spoken_path(&one.place, out.get());
        let mut name = format!("{} {}", one.name, spoken);
        if let Some(facts) = &one.facts {
            name.push(' ');
            name.push_str(facts);
        }
        let off = fieldset_disabled(cx);
        let toggle = {
            // Its label presses it too: neither does in a form being sent.
            let on_pick = on_pick.clone().filter(|_| !off);
            let key = key.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if let Some(on_pick) = &on_pick {
                    on_pick(&key, window, cx);
                }
            })
        };
        let (root, pointer) = Pressable {
            pressed: Some(on),
            focus: Some(handles[at].clone()),
            on_click: Some({
                let toggle = toggle.clone();
                // The row hears it otherwise, and would switch it back.
                Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    toggle(window, cx);
                })
            }),
            ..Pressable::new(
                box_id.clone(),
                name.into(),
                forced::take(Kind::new("button").role("checkbox")),
            )
        }
        .build(window, cx);
        let walk = handles.clone();
        let field = field.clone();
        let root = root
            .role(Role::CheckBox)
            .on_key_down(move |event, window, cx| {
                let plain = !event.keystroke.modifiers.platform
                    && !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt;
                match event.keystroke.key.as_str() {
                    "down" => {
                        if let Some(next) = walk.get(at + 1) {
                            window.focus(next, cx);
                        }
                        cx.stop_propagation();
                    }
                    "up" => {
                        match at {
                            0 => window.focus(&field, cx),
                            _ => window.focus(&walk[at - 1], cx),
                        }
                        cx.stop_propagation();
                    }
                    "space" | "enter" => {}
                    key if plain
                        && event.keystroke.key_char.is_some()
                        && key.chars().count() == 1 =>
                    {
                        window.focus(&field, cx);
                    }
                    _ => {}
                }
            });
        let row_id: ElementId = (id.clone(), format!("row-{key}")).into();
        let mark = el(&STYLES, "tickMark")
            .tag("span")
            .glyph(Icon::new(IconName::Check).size(11.));
        let tick = el(&STYLES, "tick")
            .tag("button")
            .attr("data-state", if on { "checked" } else { "unchecked" })
            .state(State::Checked, on)
            .disabled(off)
            .id(box_id.clone())
            .pointer(pointer)
            .on(root)
            .finish(move |host| {
                host.aria(Aria {
                    disabled: off,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .when(on, |tick| tick.child(mark));
        let mut label = el(&STYLES, "repo")
            .tag("label")
            .on(div()
                .id((row_id.clone(), "label"))
                .on_click(move |_, window, cx| toggle(window, cx)))
            .child(tick)
            .child(el(&STYLES, "repoName").tag("span").text(one.name.clone()))
            .child(
                el(&STYLES, "repoWhere")
                    .styling(Path::new((box_id.clone(), "where"), one.place.clone()).telling(out)),
            );
        if let Some(facts) = &one.facts {
            label = label.child(el(&STYLES, "repoFacts").tag("span").text(facts.clone()));
        }
        El::new()
            .tag("li")
            .on(div()
                .id((id.clone(), format!("item-{key}")))
                .role(Role::ListItem))
            .observed()
            .child(label)
    }
}

#[cfg(test)]
mod tests {
    use super::{RepositoryChoice, matches};

    fn found() -> Vec<RepositoryChoice> {
        vec![
            RepositoryChoice {
                id: "kestrel".into(),
                name: "kestrel".into(),
                place: "~/Projects/kestrel".into(),
                facts: Some("main · 2 h ago".into()),
            },
            RepositoryChoice {
                id: "halyard".into(),
                name: "halyard".into(),
                place: "~/Projects/halyard".into(),
                facts: None,
            },
            RepositoryChoice {
                id: "kestrel-web".into(),
                name: "kestrel-web".into(),
                place: "~/Developer/web".into(),
                facts: None,
            },
        ]
    }

    fn names(typed: &str) -> Vec<String> {
        found()
            .iter()
            .filter(|one| matches(one, typed))
            .map(|one| one.id.to_string())
            .collect()
    }

    #[test]
    fn keeps_those_whose_name_or_place_has_every_word_typed() {
        assert_eq!(names("KESTREL web"), ["kestrel-web"]);
        assert_eq!(names("developer"), ["kestrel-web"]);
        assert!(names("nowhere").is_empty());
        assert_eq!(names("").len(), 3);
        assert_eq!(names("  ").len(), 3);
    }
}

#[cfg(test)]
mod plays {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{
        AnyElement, App, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
        ParentElement as _, Render, Role, SharedString, Styled as _, TestAppContext,
        TestDispatcher, VisualTestContext, Window, div, point, px,
    };

    use althar_kit::control::fieldset;

    use super::{RepositoryChoice, RepositoryPick, RepositoryPickProps, RepositoryPickSaid};

    /// A window of GPUI's test app with the kit's theme, as the other areas' harnesses make one.
    mod harness {
        use super::*;
        use althar_kit::{ActiveTheme as _, Appearance, Theme, text::Typed as _};

        type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

        struct Harness(Draw);

        impl Render for Harness {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let theme = *cx.theme();
                div()
                    .size_full()
                    .p(px(16.))
                    .root_type(&theme)
                    .flex()
                    .items_start()
                    .child((self.0)(window, cx))
            }
        }

        pub fn app() -> TestAppContext {
            let app = TestAppContext::build(TestDispatcher::new(0), None);
            app.update(|cx| {
                gpui_kit::base::init(cx);
                althar_kit::fonts::load(cx);
                Theme::set(Appearance::Light, cx);
            });
            app
        }

        pub fn open(
            app: &mut TestAppContext,
            draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        ) -> &mut VisualTestContext {
            let (_, cx) = app.add_window_view(|_, _| Harness(Box::new(draw)));
            frame(cx);
            cx
        }

        pub fn frame(cx: &mut VisualTestContext) {
            cx.update(|window, cx| {
                althar_kit::observe::begin_frame(window);
                window.simulate_next_frame(cx);
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }

        pub fn click(at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
            cx.simulate_click(at, Modifiers::none());
            frame(cx);
        }

        pub fn keys(keys: &str, cx: &mut VisualTestContext) {
            for key in keys.split_whitespace() {
                let keystroke = cx
                    .update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
                cx.simulate_event(KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                });
                cx.simulate_event(KeyUpEvent { keystroke });
                frame(cx);
            }
        }

        pub fn typed(words: &str, cx: &mut VisualTestContext) {
            for letter in words.chars() {
                let key = match letter {
                    ' ' => "space".to_string(),
                    letter => letter.to_string(),
                };
                cx.simulate_keystrokes(&key);
                frame(cx);
            }
        }

        pub fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
            cx.update(|window, _| althar_kit::observe::nodes(window))
        }

        pub fn node(cx: &mut VisualTestContext, role: Role, name: &str) -> Node {
            nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == role && node.node.label() == Some(name))
                .unwrap_or_else(|| panic!("no {role:?} named {name:?}"))
        }

        pub fn middle(node: &Node) -> gpui_kit::Point<gpui_kit::Pixels> {
            node.bounds.center()
        }
    }

    fn choice(id: &str, name: &str, place: &str, facts: Option<&str>) -> RepositoryChoice {
        RepositoryChoice {
            id: id.into(),
            name: name.into(),
            place: place.into(),
            facts: facts.map(Into::into),
        }
    }

    fn found() -> Vec<RepositoryChoice> {
        vec![
            choice(
                "kestrel",
                "kestrel",
                "~/Projects/kestrel",
                Some("main · 2 h ago"),
            ),
            choice("halyard", "halyard", "~/Projects/halyard", None),
        ]
    }

    fn many() -> Vec<RepositoryChoice> {
        let mut many = found();
        many.push(choice(
            "kestrel-web",
            "kestrel-web",
            "~/Developer/web",
            None,
        ));
        many
    }

    type Log = Rc<RefCell<Vec<String>>>;

    fn drawn<'a>(
        repositories: Option<Vec<RepositoryChoice>>,
        picked: &[&str],
        text: RepositoryPickSaid,
        log: &Log,
        added: &Rc<RefCell<usize>>,
        app: &'a mut TestAppContext,
    ) -> &'a mut VisualTestContext {
        let (log, added) = (log.clone(), added.clone());
        let picked: Vec<SharedString> = picked.iter().map(|id| (*id).into()).collect();
        harness::open(app, move |_, _| {
            let (log, added) = (log.clone(), added.clone());
            RepositoryPick::new("pick")
                .props(RepositoryPickProps {
                    repositories: repositories.clone(),
                    picked: picked.clone(),
                    text: text.clone(),
                })
                .on_pick(move |id, _, _| log.borrow_mut().push(id.to_string()))
                .on_add(move |_, _| *added.borrow_mut() += 1)
                .into_any_element()
        })
    }

    /// Where a mark 6.9375 px into a wrapped box is painted, the box `top` down: where a field's words are.
    fn mark_at(top: f32) -> f32 {
        use gpui_kit::{ParentElement as _, Styled as _};
        let mut app = harness::app();
        let red = gpui_kit::rgb(0xff0000);
        let cx = harness::open(&mut app, move |_, _| {
            let mark = gpui_kit::div().pt(gpui_kit::px(6.9375)).child(
                gpui_kit::div()
                    .w(gpui_kit::px(10.))
                    .h(gpui_kit::px(4.))
                    .bg(red),
            );
            gpui_kit::div()
                .pt(gpui_kit::px(top))
                .child(crate::repository_pick::on_a_whole_pixel(mark))
                .into_any_element()
        });
        let red = Some(red.into());
        cx.update(|window, _| {
            (window.painted_quads().iter())
                .find(|quad| quad.background.as_solid() == red)
                .map(|quad| quad.bounds.origin.y.0 / window.scale_factor() - 16.)
                .expect("the mark")
        })
    }

    #[test]
    fn a_field_s_words_are_set_from_a_whole_pixel_a_half_up() {
        assert_eq!(mark_at(0.), 7.);
        assert_eq!(mark_at(0.5), 8.);
        assert_eq!(mark_at(0.25), 7.);
    }

    #[test]
    fn in_a_form_being_sent_no_repository_is_picked_by_its_box_or_its_name() {
        let (log, mut app) = (Log::default(), harness::app());
        let heard = log.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let heard = heard.clone();
            let pick = RepositoryPick::new("pick")
                .props(RepositoryPickProps {
                    repositories: Some(vec![RepositoryChoice {
                        facts: None,
                        id: "a".into(),
                        name: "tide".into(),
                        place: "~/code/tide".into(),
                    }]),
                    picked: vec![],
                    text: RepositoryPickSaid::default(),
                })
                .on_pick(move |id, _, _| heard.borrow_mut().push(id.to_string()));
            fieldset(true, pick).into_any_element()
        });
        let one = harness::nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::CheckBox)
            .expect("its box");
        assert!(one.node.is_disabled());
        harness::click(one.bounds.center(), cx);
        // Along its row, where its name is.
        harness::click(
            one.bounds.center() + gpui_kit::point(gpui_kit::px(60.), gpui_kit::px(0.)),
            cx,
        );
        harness::keys("tab space", cx);
        assert!(log.borrow().is_empty());
    }

    fn checkboxes(cx: &mut VisualTestContext) -> usize {
        harness::nodes(cx)
            .iter()
            .filter(|n| n.node.role() == Role::CheckBox)
            .count()
    }

    #[test]
    fn ticks_one_by_its_whole_row_and_chooses_a_folder_from_the_button_over_them() {
        let (log, added) = (Log::default(), Rc::new(RefCell::new(0)));
        let mut app = harness::app();
        let cx = drawn(
            Some(found()),
            &["halyard"],
            Default::default(),
            &log,
            &added,
            &mut app,
        );
        let halyard = harness::node(cx, Role::CheckBox, "halyard ~/Projects/halyard");
        assert_eq!(
            halyard.node.toggled(),
            Some(gpui_kit::accesskit::Toggled::True)
        );
        // Named by its path as it is drawn, which says where a folder gave way: these faces leave it short of room.
        let kestrel = harness::nodes(cx)
            .into_iter()
            .find(|node| {
                let name = node.node.label().unwrap_or_default().replace("/ ", "/");
                node.node.role() == Role::CheckBox
                    && name == "kestrel ~/Projects/kestrel main · 2 h ago"
            })
            .expect("kestrel's box");
        let bounds = kestrel.bounds;
        let _ = point(px(0.), px(0.));
        harness::click(
            gpui_kit::point(bounds.right() + gpui_kit::px(60.), bounds.center().y),
            cx,
        );
        assert_eq!(*log.borrow(), ["kestrel"]);
        let add = harness::nodes(cx)
            .into_iter()
            .find(|n| {
                n.node.role() == Role::Button
                    && n.node
                        .label()
                        .is_some_and(|l| l.starts_with("Choose a folder"))
            })
            .expect("the button");
        harness::click(add.bounds.center(), cx);
        assert_eq!(*added.borrow(), 1);
    }

    #[test]
    fn says_it_is_still_looking_and_that_it_found_none_with_choose_a_folder_still_there_and_nothing_to_find()
     {
        let (log, added) = (Log::default(), Rc::new(RefCell::new(0)));
        let mut app = harness::app();
        let cx = drawn(None, &[], Default::default(), &log, &added, &mut app);
        // Looking: no list yet, and nothing to find.
        assert!(
            !harness::nodes(cx)
                .iter()
                .any(|n| n.node.role() == Role::List)
        );
        let mut app = harness::app();
        let said = RepositoryPickSaid {
            none: Some("Nothing here.".into()),
            ..Default::default()
        };
        let cx = drawn(Some(vec![]), &[], said, &log, &added, &mut app);
        assert!(
            harness::nodes(cx)
                .iter()
                .any(|n| n.node.role() == Role::ListItem)
        );
        let find = harness::node(cx, Role::SearchInput, &super::repository_pick_text().find);
        assert!(find.node.is_disabled());
    }

    #[test]
    fn keeps_those_whose_name_or_place_has_every_word_typed_and_says_when_none_do() {
        let (log, added) = (Log::default(), Rc::new(RefCell::new(0)));
        let mut app = harness::app();
        let cx = drawn(
            Some(many()),
            &[],
            Default::default(),
            &log,
            &added,
            &mut app,
        );
        let find = harness::node(cx, Role::SearchInput, &super::repository_pick_text().find);
        harness::click(harness::middle(&find), cx);
        harness::typed("KESTREL web", cx);
        assert_eq!(checkboxes(cx), 1);
        harness::typed("zzz", cx);
        assert_eq!(checkboxes(cx), 0);
        assert!(
            harness::nodes(cx)
                .iter()
                .any(|n| n.node.role() == Role::ListItem)
        );
        // Escape empties the field, and every one is back.
        harness::keys("escape", cx);
        assert_eq!(checkboxes(cx), 3);
    }

    #[test]
    fn ticks_the_first_found_with_return_and_walks_from_the_field_down_the_rows_and_back_with_the_arrows()
     {
        let (log, added) = (Log::default(), Rc::new(RefCell::new(0)));
        let mut app = harness::app();
        let cx = drawn(
            Some(many()),
            &[],
            Default::default(),
            &log,
            &added,
            &mut app,
        );
        let find = harness::node(cx, Role::SearchInput, &super::repository_pick_text().find);
        harness::click(harness::middle(&find), cx);
        // With nothing typed, Return in the field ticks nothing: it is the step's own.
        harness::keys("enter", cx);
        assert!(log.borrow().is_empty());
        harness::typed("halyard", cx);
        harness::keys("enter", cx);
        assert_eq!(*log.borrow(), ["halyard"]);
        harness::keys("escape", cx);
        harness::keys("down", cx);
        harness::keys("down", cx);
        harness::keys("enter", cx);
        assert_eq!(log.borrow().last().map(String::as_str), Some("halyard"));
        harness::keys("up", cx);
        harness::keys("up", cx);
        harness::keys("enter", cx);
        // Back in the field, where Return with nothing typed ticks nothing.
        assert_eq!(log.borrow().len(), 2);
    }
}
