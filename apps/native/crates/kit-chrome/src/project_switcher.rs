//! `chrome/ProjectSwitcher`: the project you are in, named at the start of the bar. Open it to rename this project,
//! to see the other projects that wait on you first, and to find any other by name. Each says what it is, whether
//! anything runs in it, and when it was last touched.
//!
//! Drawn from `ProjectSwitcher.module.css`, in the kit's [`Popover`]. Its caret's turn, a `rotate(180deg)` the engine
//! doesn't draw, is [`Turning`]'s.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaCurrent, AriaExt as _, HasPopup},
    control::focus_as_drawn,
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Button, ClickHandler, Field, FieldError, IconButton, IconButtonSize, InitialFocus,
        LineInput, LiveDot, Opener, Opening, Placement, Popover, Pressable,
    },
    theme::colour,
};
use althar_words::{types::ProjectSwitcherText, words};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Subscription, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use crate::turning::Turning;

type Pick = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type Save = Rc<dyn Fn(&mut Window, &mut App)>;

static STYLES: Module = Module::new("chrome/ProjectSwitcher/ProjectSwitcher.module.css");

/// One project, as the switcher lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectSummary {
    pub id: SharedString,
    pub name: SharedString,
    /// What it is, in a line: Billing and payments surface.
    pub about: Option<SharedString>,
    /// Where it lives: its repositories.
    #[serde(rename = "where")]
    pub place: Option<SharedString>,
    /// Calls waiting on you there.
    pub yours: u32,
    /// Tasks running there.
    pub running: u32,
    /// When it was last touched: now, 2h ago.
    pub touched: Option<SharedString>,
}

/// What a story's JSON gives a switcher, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectSwitcherProps {
    pub current: ProjectSummary,
    /// Every project, this one included.
    pub projects: Vec<ProjectSummary>,
    pub open: Option<bool>,
    pub default_open: bool,
    /// Open straight into renaming, as a project menu's Rename does.
    pub renaming: Option<bool>,
}

type OnPick = Pick;
type OnRename = Pick;
type OnNew = Save;

/// What the switcher keeps between frames.
#[derive(Default)]
struct Kept {
    open: bool,
    renaming: bool,
    /// Save was pressed with no name.
    empty: bool,
    /// How many times it has opened: each opening has fresh fields.
    opening: usize,
    /// How many times renaming has begun, for a fresh field each time.
    renamings: usize,
    /// Whether the first frame has set the state from the props.
    started: bool,
    /// Whether the last frame had the rename form.
    was_renaming: bool,
    subscription: Option<Subscription>,
}

/// The project you are in: `ProjectSwitcher::new("projects", props).on_pick(…)`.
#[derive(IntoElement)]
pub struct ProjectSwitcher {
    id: ElementId,
    props: ProjectSwitcherProps,
    on_pick: Option<OnPick>,
    on_rename: Option<OnRename>,
    on_new: Option<OnNew>,
    /// Its button's states as a `States` cell forces them, taken as it is made.
    forced: Forced,
    style: StyleRefinement,
}

impl ProjectSwitcher {
    pub fn new(id: impl Into<ElementId>, props: ProjectSwitcherProps) -> ProjectSwitcher {
        ProjectSwitcher {
            id: id.into(),
            props,
            on_pick: None,
            on_rename: None,
            on_new: None,
            forced: forced::take(Kind::new("button")),
            style: StyleRefinement::default(),
        }
    }

    pub fn on_pick(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> ProjectSwitcher {
        self.on_pick = Some(Rc::new(on));
        self
    }

    /// Rename this project. Without it, there is no Rename.
    pub fn on_rename(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> ProjectSwitcher {
        self.on_rename = Some(Rc::new(on));
        self
    }

    /// Start a new project. Without it, there is no New project.
    pub fn on_new(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectSwitcher {
        self.on_new = Some(Rc::new(on));
        self
    }
}

impl Styled for ProjectSwitcher {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The part that opens the popover: the project's name and a caret.
struct Trigger {
    id: ElementId,
    name: SharedString,
    forced: Forced,
}

impl althar_kit::primitives::Presses for Trigger {}

impl Opener for Trigger {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        (
            TriggerButton {
                id: self.id,
                name: self.name,
                forced: self.forced,
                focus: opening.focus,
                expanded: opening.expanded == Some(true),
            }
            .into_any_element(),
            true,
        )
    }
}

#[derive(IntoElement)]
struct TriggerButton {
    id: ElementId,
    name: SharedString,
    forced: Forced,
    focus: FocusHandle,
    expanded: bool,
}

impl RenderOnce for TriggerButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: Some(self.focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.name.clone(), self.forced)
        }
        .build(window, cx);
        let (caret, expanded) = (self.id.clone(), self.expanded);
        el(&STYLES, "trigger")
            .tag("button")
            .id(self.id)
            .pointer(pointer)
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .on(root)
            .finish(|host| {
                host.aria(Aria {
                    has_popup: Some(HasPopup::Dialog),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(el(&STYLES, "triggerName").tag("span").text(self.name))
            // `.trigger[aria-expanded='true'] .caret { transform: rotate(180deg) }`: the caret turns over.
            .child(
                el(&STYLES, "caret").tag("svg").styling(
                    Turning::new(
                        (caret, "caret"),
                        IconName::ChevronD,
                        IconName::ChevronU,
                        180.,
                        11.,
                    )
                    .named("caret")
                    .turned(expanded),
                ),
            )
    }
}

impl RenderOnce for ProjectSwitcher {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.project_switcher;
        let id = self.id.clone();
        let ProjectSwitcherProps {
            current,
            projects,
            open,
            default_open,
            renaming,
        } = self.props.clone();
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        if !kept.read(cx).started {
            kept.update(cx, |kept, _| {
                kept.started = true;
                kept.open = open.unwrap_or(default_open);
                kept.renaming = renaming.unwrap_or(false);
            });
        } else if let Some(open) = open {
            kept.update(cx, |kept, _| kept.open = open);
        }
        let (is_open, opening) = (kept.read(cx).open, kept.read(cx).opening);
        let renaming_now = kept.read(cx).renaming && self.on_rename.is_some();

        // Opening or shutting resets what was typed.
        let change = {
            let kept = kept.downgrade();
            Rc::new(move |next: bool, window: &mut Window, cx: &mut App| {
                if let Some(kept) = kept.upgrade() {
                    kept.update(cx, |kept, _| {
                        kept.open = next;
                        if !next {
                            kept.renaming = false;
                        }
                        kept.empty = false;
                        kept.opening += 1;
                    });
                }
                window.refresh();
            })
        };
        let pick: Pick = {
            let (change, on_pick) = (change.clone(), self.on_pick.clone());
            Rc::new(move |id: &str, window: &mut Window, cx: &mut App| {
                if let Some(on) = &on_pick {
                    on(id, window, cx);
                }
                change(false, window, cx);
            })
        };

        let waiting: Vec<&ProjectSummary> = projects
            .iter()
            .filter(|p| p.id != current.id && p.yours > 0)
            .collect();

        // The find field, a fresh one each opening.
        let find =
            window.use_keyed_state((id.clone(), format!("find-{opening}")), cx, |window, cx| {
                InputState::new(window, cx).placeholder(t.find)
            });
        let theme = cx.theme().tokens;
        find.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                diagnostics: althar_kit::spelling::marks(),
                ..InputEditorStyle::default()
            })
        });
        let query = find.read(cx).value().trim().to_lowercase();
        let rest: Vec<&ProjectSummary> = projects
            .iter()
            .filter(|p| {
                !waiting.iter().any(|w| w.id == p.id)
                    && (query.is_empty() || p.name.to_lowercase().contains(&query))
            })
            .collect();
        // Typing narrows the list.
        if kept.read(cx).subscription.is_none() || kept.read(cx).was_renaming != renaming_now {
            let subscription = window.subscribe(&find, cx, |_, event, window, _| {
                if matches!(event, InputEvent::Change) {
                    window.refresh();
                }
            });
            kept.update(cx, |kept, _| kept.subscription = Some(subscription));
        }

        let mut panel: Vec<AnyElement> = Vec::new();
        panel.push(
            self.current_head(&current, renaming_now, &kept, &t, window, cx)
                .into_any_element(),
        );
        if !waiting.is_empty() {
            panel.push(
                El::new()
                    .tag("section")
                    .on(div()
                        .id((id.clone(), "waiting"))
                        .role(Role::Region)
                        .aria_label(t.yours_head))
                    .observed()
                    .child(
                        el(&STYLES, "head")
                            .tag("div")
                            .attr("aria-hidden", "true")
                            .text(t.yours_head),
                    )
                    .child(self.list(&waiting, &current, &pick, &t, window, cx))
                    .into_any_element(),
            );
        }
        panel.push(
            el(&STYLES, "find")
                .tag("label")
                .child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Search).size(12.)),
                )
                .child(
                    el(&STYLES, "findField").tag("input").element(
                        div()
                            .id((id.clone(), "find"))
                            .track_focus(&find.read(cx).focus_handle(cx))
                            .role(Role::TextInput)
                            .aria_label(t.find)
                            .when(!find.read(cx).value().is_empty(), |field| {
                                field.aria_value(find.read(cx).value())
                            })
                            .flex_1()
                            .min_w(px(0.))
                            .child(LineInput::new(&find))
                            .observe(),
                    ),
                )
                .into_any_element(),
        );
        panel.push(
            self.list(&rest, &current, &pick, &t, window, cx)
                .into_any_element(),
        );
        if rest.is_empty() {
            panel.push(el(&STYLES, "none").tag("p").text(t.none).into_any_element());
        }
        if let Some(on_new) = self.on_new.clone() {
            let change = change.clone();
            let (root, pointer) = Pressable {
                on_click: Some(
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        on_new(window, cx);
                        change(false, window, cx);
                    }) as ClickHandler,
                ),
                ..Pressable::new(
                    (id.clone(), "add").into(),
                    t.add.into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            panel.push(
                el(&STYLES, "row add")
                    .tag("button")
                    .id((id.clone(), "add"))
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Plus).size(12.)),
                    )
                    .text(t.add)
                    .into_any_element(),
            );
        }

        let escape_kept = kept.downgrade();
        let mut pop = Popover::new(
            (id.clone(), "pop"),
            Trigger {
                id: (id.clone(), "trigger").into(),
                name: current.name.clone(),
                forced: self.forced,
            },
            t.label,
        )
        .width(330.)
        .padded(false)
        .initial_focus(InitialFocus::Panel)
        .placement(Placement::Below)
        .open(is_open)
        .on_open_change({
            let change = change.clone();
            move |next, window, cx| change(next, window, cx)
        })
        .on_escape_key_down(move |key, window, cx| {
            // Out of renaming first; the next Escape closes.
            let Some(kept) = escape_kept.upgrade() else {
                return;
            };
            if kept.read(cx).renaming {
                key.prevent_default();
                kept.update(cx, |kept, _| {
                    kept.renaming = false;
                    kept.empty = false;
                });
                window.refresh();
            }
        });
        // `.pop { padding: 5px }`
        pop.style().padding.top = Some(px(5.).into());
        pop.style().padding.bottom = Some(px(5.).into());
        pop.style().padding.left = Some(px(5.).into());
        pop.style().padding.right = Some(px(5.).into());
        for child in panel {
            pop = pop.child(child);
        }
        pop
    }
}

impl ProjectSwitcher {
    /// The project's name and where it lives, with Rename; or the form that renames it.
    fn current_head(
        &self,
        current: &ProjectSummary,
        renaming: bool,
        kept: &gpui_kit::Entity<Kept>,
        t: &ProjectSwitcherText,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let id = self.id.clone();
        let head = el(&STYLES, "current");
        if renaming {
            return head.child(rename_form(
                &id,
                current,
                self.on_rename.clone(),
                kept,
                t,
                window,
                cx,
            ));
        }
        let pencil_focus =
            althar_kit::control::focus_handle(&(id.clone(), "pencil").into(), window, cx);
        // Back to Rename when renaming ends, so the focus stays in the panel.
        if kept.read(cx).was_renaming {
            focus_as_drawn(&pencil_focus, window, cx);
        }
        kept.update(cx, |kept, _| kept.was_renaming = false);
        let mut text = el(&STYLES, "currentText").tag("span").child(
            el(&STYLES, "currentName")
                .tag("span")
                .text(current.name.clone()),
        );
        if let Some(place) = current.place.clone().filter(|place| !place.is_empty()) {
            text = text.child(el(&STYLES, "about").tag("span").text(place));
        }
        let head = head.child(text);
        match &self.on_rename {
            Some(_) => {
                let kept = kept.downgrade();
                head.element(
                    IconButton::new((id, "rename"), IconName::Pencil, t.rename)
                        .size(IconButtonSize::Small)
                        .track_focus(&pencil_focus)
                        .on_click(move |_, window, cx| {
                            if let Some(kept) = kept.upgrade() {
                                kept.update(cx, |kept, _| {
                                    kept.renaming = true;
                                    kept.renamings += 1;
                                });
                                window.refresh();
                            }
                        }),
                )
            }
            None => head,
        }
    }

    /// A list of projects, each a way into its own.
    fn list(
        &self,
        projects: &[&ProjectSummary],
        current: &ProjectSummary,
        pick: &Pick,
        t: &ProjectSwitcherText,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let mut list = el(&STYLES, "list")
            .tag("ul")
            .on(div()
                .id((
                    self.id.clone(),
                    SharedString::from(format!(
                        "list-{}",
                        projects.first().map_or("", |p| p.id.as_ref())
                    )),
                ))
                .role(Role::List))
            .observed();
        for project in projects {
            list = list.child(self.row(project, current, pick, t, window, cx));
        }
        list
    }

    fn row(
        &self,
        p: &ProjectSummary,
        current: &ProjectSummary,
        pick: &Pick,
        t: &ProjectSwitcherText,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let is_current = p.id == current.id;
        let yours = p.yours > 0 && !is_current;
        // Its name is its words, read in order, the dot's meaning set off after the name.
        let mut parts = vec![p.name.to_string()];
        parts.extend(p.about.iter().map(ToString::to_string));
        if yours {
            parts.push(t.after(&t.yours(f64::from(p.yours))));
        }
        if p.running > 0 {
            parts.push(t.after(t.running));
        }
        parts.extend(p.touched.iter().map(ToString::to_string));
        let name = parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let (on, key) = (pick.clone(), p.id.clone());
        let row_id: ElementId =
            (self.id.clone(), SharedString::from(format!("row-{}", p.id))).into();
        let (root, pointer) = Pressable {
            on_click: Some(
                Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on(&key, window, cx)
                }) as ClickHandler,
            ),
            ..Pressable::new(
                row_id.clone(),
                name.into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        let mut main = el(&STYLES, "main").tag("span").child(
            el(&STYLES, "name")
                .attr("dir", "auto")
                .tag("span")
                .text(p.name.clone()),
        );
        if let Some(about) = p.about.clone().filter(|about| !about.is_empty()) {
            main = main.child(el(&STYLES, "about").tag("span").text(about));
        }
        let mut meta = el(&STYLES, "meta").tag("span");
        if yours {
            meta = meta.child(
                el(&STYLES, "yours")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(p.yours.to_string()),
            );
        }
        if p.running > 0 {
            meta = meta.element(LiveDot::new((row_id.clone(), "running")));
        }
        if let Some(touched) = p.touched.clone().filter(|touched| !touched.is_empty()) {
            meta = meta.child(el(&STYLES, "touched").tag("span").text(touched));
        }
        let mut row = el(&STYLES, "row")
            .tag("button")
            .id(row_id)
            .pointer(pointer)
            .on(root)
            .finish(move |host| {
                host.aria(Aria {
                    current: is_current.then_some(AriaCurrent::True),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            });
        if is_current {
            row = row.attr("aria-current", "true");
        }
        El::new()
            .tag("li")
            .on(div()
                .id((
                    self.id.clone(),
                    SharedString::from(format!("item-{}", p.id)),
                ))
                .role(Role::ListItem))
            .observed()
            .child(row.child(main).child(meta))
    }
}

/// The form that renames the project: its name in a field, and Save.
fn rename_form(
    id: &ElementId,
    current: &ProjectSummary,
    on_rename: Option<OnRename>,
    kept: &gpui_kit::Entity<Kept>,
    t: &ProjectSwitcherText,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let field_id: ElementId = (
        id.clone(),
        SharedString::from(format!("name-{}", kept.read(cx).renamings)),
    )
        .into();
    let first = current.name.clone();
    let input = window.use_keyed_state((field_id.clone(), "line"), cx, move |window, cx| {
        InputState::new(window, cx).default_value(first)
    });
    let empty = kept.read(cx).empty;
    // As it opens: into the name, with the focus; and back into it where Save found it empty.
    let focus_asked = Rc::new(std::cell::Cell::new(!kept.read(cx).was_renaming || empty));
    if !kept.read(cx).was_renaming {
        kept.update(cx, |kept, _| kept.was_renaming = true);
        input.update(cx, |input, cx| input.select_all(window, cx));
    }
    let save: Save = {
        let (kept, input, name, on_rename) = (
            kept.downgrade(),
            input.downgrade(),
            current.name.clone(),
            on_rename,
        );
        Rc::new(move |window, cx| {
            let (Some(kept), Some(input)) = (kept.upgrade(), input.upgrade()) else {
                return;
            };
            let said = input.read(cx).value().trim().to_string();
            if said.is_empty() {
                kept.update(cx, |kept, _| kept.empty = true);
                window.refresh();
                return;
            }
            if said != name.as_ref()
                && let Some(on) = &on_rename
            {
                on(&said, window, cx);
            }
            kept.update(cx, |kept, _| {
                kept.renaming = false;
                kept.empty = false;
            });
            window.refresh();
        })
    };
    // Enter saves, as a form submits; typing takes the complaint away.
    let (weak, saved) = (kept.downgrade(), save.clone());
    let subscription = window.subscribe(&input, cx, move |_, event, window, cx| match event {
        InputEvent::PressEnter { .. } => saved(window, cx),
        InputEvent::Change => {
            if let Some(kept) = weak.upgrade() {
                kept.update(cx, |kept, _| kept.empty = false);
                window.refresh();
            }
        }
        _ => {}
    });
    kept.update(cx, |kept, _| kept.subscription = Some(subscription));

    let mut field = Field::new(field_id)
        .aria_label(t.rename_label)
        .invalid(empty)
        .focus_when(focus_asked)
        .flex_1()
        .min_w(px(0.))
        .h(px(30.))
        .render(window, cx);
    let _ = &mut field;
    let button =
        Button::new((id.clone(), "save"), t.save).on_click(move |_, window, cx| save(window, cx));
    let mut form = el(&STYLES, "rename")
        .tag("form")
        .element(field)
        .element(button);
    if empty {
        form = form.element(FieldError::new((id.clone(), "empty"), t.empty_name));
    }
    form
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use althar_tokens as tokens;

    use super::*;
    use crate::harness;

    fn project(id: &str, name: &str, yours: u32, running: u32) -> ProjectSummary {
        ProjectSummary {
            id: id.to_string().into(),
            name: name.to_string().into(),
            about: Some(format!("{name} about").into()),
            place: Some(format!("{id}-api").into()),
            yours,
            running,
            touched: Some("2h ago".into()),
        }
    }

    fn props(open: bool, renaming: bool) -> ProjectSwitcherProps {
        ProjectSwitcherProps {
            current: project("kestrel", "Kestrel", 4, 4),
            projects: vec![
                project("kestrel", "Kestrel", 4, 4),
                project("halyard", "Halyard", 0, 1),
                project("tessera", "Tessera", 2, 0),
                project("ferrous", "Ferrous", 0, 0),
            ],
            default_open: open,
            renaming: Some(renaming),
            ..ProjectSwitcherProps::default()
        }
    }

    type Log = Rc<RefCell<Vec<String>>>;

    fn switcher(
        props: ProjectSwitcherProps,
        log: &Log,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let log = log.clone();
        move |_, _| {
            let (picked, renamed, new) = (log.clone(), log.clone(), log.clone());
            ProjectSwitcher::new("projects", props.clone())
                .on_pick(move |id, _, _| picked.borrow_mut().push(format!("pick {id}")))
                .on_rename(move |name, _, _| renamed.borrow_mut().push(format!("rename {name}")))
                .on_new(move |_, _| new.borrow_mut().push("new".into()))
                .into_any_element()
        }
    }

    fn has(cx: &mut gpui_kit::VisualTestContext, role: Role, name: &str) -> bool {
        harness::nodes(cx)
            .iter()
            .any(|n| n.node.role() == role && n.node.label() == Some(name))
    }

    /// `Picking`: choosing a project asks for it and shuts the list.
    #[test]
    fn picking_a_project_shuts_the_list() {
        let log = Log::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, switcher(props(false, false), &log));
        let trigger = harness::node(cx, Role::Button, "Kestrel");
        harness::click(harness::middle(&trigger), cx);
        harness::after(tokens::ENTER, cx);
        let row = harness::nodes(cx)
            .into_iter()
            .find(|n| {
                n.layer == 1
                    && n.node.role() == Role::Button
                    && n.node.label().is_some_and(|l| l.starts_with("Tessera"))
            })
            .expect("Tessera");
        harness::click(harness::middle(&row), cx);
        assert_eq!(*log.borrow(), ["pick tessera"]);
        harness::shut(cx);
        assert!(
            !harness::nodes(cx)
                .iter()
                .any(|n| n.node.role() == Role::Dialog)
        );
    }

    /// The projects that wait on you come first, under their own head.
    #[test]
    fn the_projects_that_wait_on_you_come_first() {
        let log = Log::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, switcher(props(true, false), &log));
        harness::after(tokens::ENTER, cx);
        assert!(has(cx, Role::Region, "Needs you"));
        let texts = harness::texts(cx);
        let at = |words: &str| texts.iter().position(|t| t == words);
        assert!(at("Tessera") < at("Halyard"), "{texts:?}");
    }

    /// `Finding`: typing narrows the list; nothing found says so.
    #[test]
    fn finding_narrows_the_list() {
        let log = Log::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, switcher(props(true, false), &log));
        harness::after(tokens::ENTER, cx);
        let find = harness::node(cx, Role::TextInput, "Find a project");
        harness::click(harness::middle(&find), cx);
        harness::typed("fer", cx);
        let rows = |cx: &mut gpui_kit::VisualTestContext, name: &str| {
            harness::nodes(cx).iter().any(|n| {
                n.layer == 1
                    && n.node.role() == Role::Button
                    && n.node.label().is_some_and(|l| l.starts_with(name))
            })
        };
        assert!(rows(cx, "Ferrous"));
        assert!(!rows(cx, "Halyard"));
        harness::typed("zzz", cx);
        assert!(
            harness::texts(cx)
                .iter()
                .any(|t| t == "No project by that name")
        );
    }

    /// `RenamingIt`: Rename turns the name into a field; Save keeps what was typed.
    #[test]
    fn renaming_it_keeps_what_was_typed() {
        let log = Log::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, switcher(props(true, false), &log));
        harness::after(tokens::ENTER, cx);
        let rename = harness::node(cx, Role::Button, "Rename");
        harness::click(harness::middle(&rename), cx);
        let field = harness::node(cx, Role::TextInput, "The project’s name");
        assert_eq!(field.node.value(), Some("Kestrel"));
        for _ in 0.."Kestrel".len() {
            harness::keys("backspace", cx);
        }
        harness::typed("Kestrel Payments", cx);
        let save = harness::node(cx, Role::Button, "Save");
        harness::click(harness::middle(&save), cx);
        assert_eq!(*log.borrow(), ["rename Kestrel Payments"]);
        harness::node(cx, Role::Button, "Rename");
    }

    /// Save with no name says so, and keeps nothing.
    #[test]
    fn an_empty_name_is_not_kept() {
        let log = Log::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, switcher(props(true, true), &log));
        harness::after(tokens::ENTER, cx);
        let field = harness::node(cx, Role::TextInput, "The project’s name");
        harness::click(harness::middle(&field), cx);
        for _ in 0.."Kestrel".len() {
            harness::keys("backspace", cx);
        }
        let save = harness::node(cx, Role::Button, "Save");
        harness::click(harness::middle(&save), cx);
        assert!(log.borrow().is_empty());
        let said = harness::texts(cx);
        assert!(said.iter().any(|t| t == "Give it a name"), "{said:?}");
    }

    /// `RenamingIt`'s Escape: out of renaming first, back to Rename; Escapes after it close its tooltip, then the list.
    #[test]
    fn escape_leaves_renaming_before_it_closes() {
        let log = Log::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, switcher(props(true, true), &log));
        harness::after(tokens::ENTER, cx);
        harness::keys("escape", cx);
        harness::shut(cx);
        harness::node(cx, Role::Button, "Rename");
        // Focus given back to it opens its tooltip, which an Escape shuts before what is under it, as Radix's layers
        // take one each.
        harness::keys("escape", cx);
        harness::shut(cx);
        harness::node(cx, Role::Button, "Rename");
        harness::keys("escape", cx);
        harness::shut(cx);
        assert!(
            !harness::nodes(cx)
                .iter()
                .any(|n| n.node.role() == Role::Dialog)
        );
    }

    /// `SwitchOnly`: without Rename and New project, it only switches.
    #[test]
    fn without_handlers_it_only_switches() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            ProjectSwitcher::new("projects", props(true, false))
                .on_pick(|_, _, _| {})
                .into_any_element()
        });
        harness::after(tokens::ENTER, cx);
        assert!(!has(cx, Role::Button, "Rename"));
        assert!(!has(cx, Role::Button, "New project"));
    }

    /// `New project` asks for one and shuts the list.
    #[test]
    fn new_project_asks_for_one() {
        let log = Log::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, switcher(props(true, false), &log));
        harness::after(tokens::ENTER, cx);
        let add = harness::node(cx, Role::Button, "New project");
        harness::click(harness::middle(&add), cx);
        assert_eq!(*log.borrow(), ["new"]);
    }
}
