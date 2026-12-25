//! `chrome/BackCrumb`: when a task takes the whole window, the way out sits where the eye starts, like a breadcrumb:
//! back to the project, with its key, then which task this is. Given a way to rename it, the title is a button that
//! turns into a field in place: Enter keeps what was typed, Escape puts it back, and leaving the field keeps it too,
//! as a project's name does. A title emptied is not kept.
//!
//! Drawn from `BackCrumb.module.css`. The title's `title` attribute (the whole of a long title on hover) has no
//! counterpart in GPUI.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::picture::Picture,
    motion::named::names,
    observe::Observe as _,
    primitives::{
        ClickHandler, Field, Opener, Opening, Placement, Pressable, Tooltip, VisuallyHidden,
    },
};
use althar_words::{types::BackCrumbText, words};
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Subscription, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

/// `arrow` at 12px, as `.arrow { transform: scaleX(-1) }` turns it: the engine draws no flip, so the drawing is
/// mirrored in its own document (Iconoir's `arrow-right`, stroke as `Icon` sets it at that size).
const BACK_ARROW: &str = r#"<svg viewBox="0 0 24 24" width="12" height="12" stroke-width="2.4" fill="none" xmlns="http://www.w3.org/2000/svg" color="currentColor"><g transform="matrix(-1 0 0 1 24 0)"><path d="M3 12L21 12M21 12L12.5 3.5M21 12L12.5 20.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"></path></g></svg>"#;

type SetEditing = Rc<dyn Fn(bool, &mut Window, &mut App)>;

static STYLES: Module = Module::new("chrome/BackCrumb/BackCrumb.module.css");

/// What a story's JSON gives a crumb, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackCrumbProps {
    /// Where back goes: the project's name.
    pub to: SharedString,
    /// The key that goes back, said in the way back's tooltip; the consumer binds it.
    pub kbd: Option<SharedString>,
    /// Where you are now: the task's number.
    pub task: Option<SharedString>,
    pub title: Option<SharedString>,
    /// What the title shows in place of itself while it is being typed in.
    pub shown: Option<SharedString>,
    /// What it was renamed to that didn't go through: the field opens on it, to send again.
    pub unsent: Option<SharedString>,
    /// The title as the page's heading, at this rank.
    pub title_level: Option<u8>,
    /// How long a title may be.
    pub max_length: Option<usize>,
    /// Whether the title is being edited, where the consumer starts that too; otherwise the crumb keeps track.
    pub editing: Option<bool>,
}

type OnBack = Rc<dyn Fn(&mut Window, &mut App)>;
type OnRename = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnEditing = SetEditing;

/// What the crumb keeps between frames.
#[derive(Default)]
struct Kept {
    /// Editing, where the consumer doesn't say.
    own: bool,
    /// An emptied title was refused.
    problem: bool,
    /// Set once the edit is over, so the blur of a field taken away doesn't keep it a second time.
    finished: bool,
    /// Whether the last frame had the field.
    was_editing: bool,
    subscription: Option<Subscription>,
}

/// The way back, and which task this is: `BackCrumb::new("crumb", "Kestrel", on_back)`.
#[derive(IntoElement)]
pub struct BackCrumb {
    id: ElementId,
    props: BackCrumbProps,
    on_back: OnBack,
    on_rename: Option<OnRename>,
    on_editing_change: Option<OnEditing>,
    style: StyleRefinement,
}

impl BackCrumb {
    pub fn new(
        id: impl Into<ElementId>,
        to: impl Into<SharedString>,
        on_back: impl Fn(&mut Window, &mut App) + 'static,
    ) -> BackCrumb {
        BackCrumb {
            id: id.into(),
            props: BackCrumbProps {
                to: to.into(),
                ..BackCrumbProps::default()
            },
            on_back: Rc::new(on_back),
            on_rename: None,
            on_editing_change: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: BackCrumbProps) -> BackCrumb {
        self.props = props;
        self
    }

    pub fn kbd(mut self, kbd: impl Into<SharedString>) -> BackCrumb {
        self.props.kbd = Some(kbd.into());
        self
    }

    pub fn task(mut self, task: impl Into<SharedString>) -> BackCrumb {
        self.props.task = Some(task.into());
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> BackCrumb {
        self.props.title = Some(title.into());
        self
    }

    pub fn editing(mut self, editing: bool) -> BackCrumb {
        self.props.editing = Some(editing);
        self
    }

    /// Renames it to a new title, trimmed and different from the one it has. Without it, the title is only read.
    pub fn on_rename(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> BackCrumb {
        self.on_rename = Some(Rc::new(on));
        self
    }

    /// Whether `on_rename` is given: a story's mock handler stands in for one.
    pub fn renames(mut self) -> BackCrumb {
        self.on_rename.get_or_insert_with(|| Rc::new(|_, _, _| {}));
        self
    }

    pub fn on_editing_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> BackCrumb {
        self.on_editing_change = Some(Rc::new(on));
        self
    }
}

impl Styled for BackCrumb {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for BackCrumb {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t: BackCrumbText = words().kit.chrome.back_crumb;
        let id = self.id.clone();
        let props = self.props;
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        let editing = props.editing.unwrap_or(kept.read(cx).own)
            && self.on_rename.is_some()
            && props.title.is_some();
        let set_editing = {
            let (kept, on) = (kept.downgrade(), self.on_editing_change.clone());
            Rc::new(move |next: bool, window: &mut Window, cx: &mut App| {
                if let Some(kept) = kept.upgrade() {
                    kept.update(cx, |kept, _| kept.own = next);
                }
                if let Some(on) = &on {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };

        let back = BackButton {
            id: (id.clone(), "back").into(),
            to: props.to.clone(),
            label: t.back(&props.to).into(),
            on_back: self.on_back.clone(),
            focus: None,
            forced: forced::take(Kind::new("button").attr("aria-label", &t.back(&props.to))),
        };
        let back: AnyElement = match &props.kbd {
            None => back.into_any_element(),
            Some(kbd) => Tooltip::new((id.clone(), "tip"), back, t.back(&props.to))
                .kbd(kbd.clone())
                .placement(Placement::Below)
                .into_any_element(),
        };

        let mut crumb = el(&STYLES, "crumb")
            .tag("nav")
            .on(div()
                .id(id.clone())
                .role(Role::Navigation)
                .aria_label(t.label))
            .observed()
            .refine(&self.style)
            .element(back);

        if props.task.is_some() || props.title.is_some() {
            let mut here = el(&STYLES, "here").tag("span").attr("aria-current", "page");
            if let Some(task) = props.task.clone().filter(|task| !task.is_empty()) {
                here = here.child(el(&STYLES, "task").tag("span").text(task));
            }
            if let Some(title) = props.title.clone().filter(|title| !title.is_empty()) {
                let shown = props.shown.clone().unwrap_or(title.clone());
                let level = props.title_level;
                let heading = {
                    let id = id.clone();
                    // Named by what it holds, as Chromium names a heading: its words, or the button that renames it.
                    let name: SharedString = match &self.on_rename {
                        None => shown.clone(),
                        Some(_) => t.rename_named(t.rename, &title).into(),
                    };
                    let (whole, shown_as) = (title.clone(), shown.clone());
                    move |inside: El| match level {
                        None => el(&STYLES, "title").tag("span").child(inside),
                        Some(level) => el(&STYLES, "title")
                            .tag(match level {
                                1 => "h1",
                                2 => "h2",
                                3 => "h3",
                                4 => "h4",
                                5 => "h5",
                                _ => "h6",
                            })
                            .attr("title", whole.clone())
                            .on(div()
                                .id((id.clone(), "heading"))
                                .role(Role::Heading)
                                .aria_level(level as usize)
                                .aria_label(name.clone()))
                            .observed()
                            .element(names(&shown_as))
                            .child(inside),
                    }
                };
                let part = if editing {
                    self::edit(
                        &id,
                        &title,
                        props.unsent.clone(),
                        props.max_length,
                        &kept,
                        self.on_rename.clone(),
                        set_editing.clone(),
                        &t,
                        cx,
                    )
                } else {
                    kept.update(cx, |kept, _| kept.was_editing = false);
                    match &self.on_rename {
                        None => heading(El::new().tag("span").text(shown)),
                        Some(_) => {
                            let on_edit = set_editing.clone();
                            let rename = Pressable {
                                on_click: Some(Rc::new(
                                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                        on_edit(true, window, cx)
                                    },
                                ) as ClickHandler),
                                ..Pressable::new(
                                    (id.clone(), "rename").into(),
                                    t.rename_named(t.rename, &title).into(),
                                    forced::take(Kind::new("button")),
                                )
                            };
                            let (root, pointer) = rename.build(window, cx);
                            heading(
                                // A button is an `inline-block` by the browser's own sheet: its box is its
                                // line's height, not its words' own, in the heading's line.
                                el(&STYLES, "rename")
                                    .attr("dir", "auto")
                                    .tag("button")
                                    .style("display", "inline-block")
                                    .id((id.clone(), "rename-button"))
                                    .pointer(pointer)
                                    .on(root)
                                    .observed()
                                    .text(shown),
                            )
                        }
                    }
                };
                here = here.child(part);
            }
            crumb = crumb
                .child(
                    el(&STYLES, "sep")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text("/"),
                )
                .child(here);
        }
        crumb
    }
}

/// The field the title turns into, in place, and what it does with what was typed.
#[allow(clippy::too_many_arguments)]
fn edit(
    id: &ElementId,
    title: &SharedString,
    unsent: Option<SharedString>,
    max_length: Option<usize>,
    kept: &gpui_kit::Entity<Kept>,
    on_rename: Option<OnRename>,
    set_editing: SetEditing,
    t: &BackCrumbText,
    cx: &mut App,
) -> El {
    let problem = kept.read(cx).problem;
    let escape = {
        let (kept, done) = (kept.downgrade(), set_editing.clone());
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key == "escape" {
                // Escape puts the title back before it closes anything.
                if let Some(kept) = kept.upgrade() {
                    kept.update(cx, |kept, _| kept.finished = true);
                }
                done(false, window, cx);
                cx.stop_propagation();
            }
        }
    };
    el(&STYLES, "edit")
        .tag("span")
        .on(div().id((id.clone(), "edit")).on_key_down(escape))
        // `.field { width: 100%; height: 24px; font-size: 12.5px }`, set on the field itself.
        .element(TitleField {
            id: (id.clone(), "field").into(),
            title: title.clone(),
            unsent,
            max_length,
            problem,
            kept: kept.clone(),
            on_rename,
            set_editing,
            label: t.rename,
        })
        .when(problem, |edit| {
            edit.child(
                El::new()
                    .tag("span")
                    .on(div().id((id.clone(), "alert")).role(Role::Alert))
                    .observed()
                    .element(VisuallyHidden::new(t.empty)),
            )
        })
}

/// The field and what listens to it.
#[derive(IntoElement)]
struct TitleField {
    id: ElementId,
    title: SharedString,
    unsent: Option<SharedString>,
    max_length: Option<usize>,
    problem: bool,
    kept: gpui_kit::Entity<Kept>,
    on_rename: Option<OnRename>,
    set_editing: SetEditing,
    label: &'static str,
}

impl RenderOnce for TitleField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let first = self.unsent.clone().unwrap_or(self.title.clone());
        let input = window.use_keyed_state((self.id.clone(), "line"), cx, move |window, cx| {
            InputState::new(window, cx).default_value(first)
        });
        let focus = Rc::new(Cell::new(false));
        if !self.kept.read(cx).was_editing {
            // As it opens: the title in it, selected, with the focus.
            self.kept.update(cx, |kept, _| {
                kept.was_editing = true;
                kept.finished = false;
                kept.problem = false;
            });
            input.update(cx, |input, cx| input.select_all(window, cx));
            focus.set(true);
            // What leaves, and what is typed, are heard while it is open.
            let (weak, title) = (self.kept.downgrade(), self.title.clone());
            let (on_rename, done) = (self.on_rename.clone(), self.set_editing.clone());
            let subscription = window.subscribe(&input, cx, move |state, event, window, cx| {
                let Some(kept) = weak.upgrade() else { return };
                match event {
                    InputEvent::Change => {
                        kept.update(cx, |kept, _| kept.problem = false);
                        window.refresh();
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => keep(
                        &kept,
                        state.read(cx).value().as_ref(),
                        &title,
                        matches!(event, InputEvent::Blur),
                        on_rename.as_ref(),
                        &done,
                        window,
                        cx,
                    ),
                    _ => {}
                }
            });
            self.kept
                .update(cx, |kept, _| kept.subscription = Some(subscription));
        }
        // Drawn here, not as a component of its own (which is a view, keeping its state under its own scope): the
        // line it keeps is the one made above.
        Field::new(self.id)
            .aria_label(self.label)
            .invalid(self.problem)
            .when_some(self.max_length, Field::max_length)
            .focus_when(focus)
            .w_full()
            .h(px(24.))
            .text_size(px(12.5))
            .render(window, cx)
    }
}

/// Keeps what was typed: a new title goes out; an emptied one stays to be fixed after Enter, and goes back when the
/// focus leaves.
#[allow(clippy::too_many_arguments)]
fn keep(
    kept: &gpui_kit::Entity<Kept>,
    typed: &str,
    title: &str,
    leaving: bool,
    on_rename: Option<&OnRename>,
    set_editing: &SetEditing,
    window: &mut Window,
    cx: &mut App,
) {
    if kept.read(cx).finished {
        return;
    }
    let trimmed = typed.trim();
    if trimmed.is_empty() {
        if leaving {
            kept.update(cx, |kept, _| kept.finished = true);
            set_editing(false, window, cx);
        } else {
            kept.update(cx, |kept, _| kept.problem = true);
            window.refresh();
        }
        return;
    }
    kept.update(cx, |kept, _| kept.finished = true);
    set_editing(false, window, cx);
    if trimmed != title
        && let Some(on) = on_rename
    {
        on(trimmed, window, cx);
    }
}

/// Back to the project, by its name.
#[derive(IntoElement)]
struct BackButton {
    id: ElementId,
    to: SharedString,
    label: SharedString,
    on_back: OnBack,
    focus: Option<gpui_kit::FocusHandle>,
    forced: Forced,
}

impl althar_kit::primitives::Presses for BackButton {}

impl Opener for BackButton {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.focus = Some(opening.focus);
        (self.into_any_element(), true)
    }
}

impl RenderOnce for BackButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_back = self.on_back.clone();
        let (root, pointer) = Pressable {
            on_click: Some(
                Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on_back(window, cx)
                }) as ClickHandler,
            ),
            focus: self.focus.clone(),
            ..Pressable::new(self.id.clone(), self.label.clone(), self.forced)
        }
        .build(window, cx);
        let _ = cx.theme();
        el(&STYLES, "back")
            .tag("button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .child(
                el(&STYLES, "arrow").tag("svg").styling(
                    div()
                        .flex_none()
                        .size(px(12.))
                        .child(Picture::new(BACK_ARROW)),
                ),
            )
            .child(el(&STYLES, "to").tag("span").text(self.to))
            .finish(|host| host.observe().into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::Role;

    use super::*;
    use crate::harness;

    const TITLE: &str = "Add a retry";

    fn crumb(
        renamed: &Rc<RefCell<Vec<String>>>,
        editing: Option<Rc<RefCell<Vec<bool>>>>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let renamed = renamed.clone();
        move |_, _| {
            let renamed = renamed.clone();
            let mut crumb = BackCrumb::new("crumb", "Kestrel", |_, _| {})
                .task("#12")
                .title(TITLE)
                .on_rename(move |title, _, _| renamed.borrow_mut().push(title.to_string()));
            if let Some(editing) = editing.clone() {
                crumb = crumb.on_editing_change(move |on, _, _| editing.borrow_mut().push(on));
            }
            crumb.into_any_element()
        }
    }

    fn field(cx: &mut gpui_kit::VisualTestContext) -> althar_kit::observe::Node {
        harness::node(cx, Role::TextInput, "Rename")
    }

    /// The way back is a button named by the project; the crumb is a navigation.
    #[test]
    fn goes_back_to_the_project() {
        let went = Rc::new(Cell::new(0));
        let mut app = harness::app();
        let seen = went.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let seen = seen.clone();
            BackCrumb::new("crumb", "Kestrel", move |_, _| seen.set(seen.get() + 1))
                .title(TITLE)
                .into_any_element()
        });
        harness::node(cx, Role::Navigation, "Where you are");
        let back = harness::node(cx, Role::Button, "Back to Kestrel");
        harness::click(harness::middle(&back), cx);
        assert_eq!(went.get(), 1);
    }

    /// Without a way to rename it, the title is only read.
    #[test]
    fn reads_a_title_it_cannot_rename() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            BackCrumb::new("crumb", "Kestrel", |_, _| {})
                .title(TITLE)
                .into_any_element()
        });
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|n| n.node.role() != Role::Button
                    || !n.node.label().is_some_and(|l| l.starts_with("Rename")))
        );
        assert!(harness::texts(cx).iter().any(|t| t == TITLE));
    }

    /// Pressing the title opens it to edit, selected; Enter keeps what was typed, trimmed.
    #[test]
    fn opens_the_title_to_edit_and_keeps_a_new_one_on_enter() {
        let renamed = Rc::new(RefCell::new(Vec::new()));
        let editing = Rc::new(RefCell::new(Vec::new()));
        let mut app = harness::app();
        let cx = harness::open(&mut app, crumb(&renamed, Some(editing.clone())));
        let button = harness::node(cx, Role::Button, "Rename: Add a retry");
        harness::click(harness::middle(&button), cx);
        assert_eq!(*editing.borrow(), [true]);
        assert_eq!(field(cx).node.value(), Some(TITLE));
        harness::keys("cmd-a", cx);
        harness::typed("  Add a retry to checkout ", cx);
        harness::keys("enter", cx);
        assert_eq!(*renamed.borrow(), ["Add a retry to checkout"]);
        assert_eq!(*editing.borrow(), [true, false]);
        harness::node(cx, Role::Button, "Rename: Add a retry");
    }

    /// The same title keeps nothing.
    #[test]
    fn keeps_nothing_where_the_title_is_the_same() {
        let renamed = Rc::new(RefCell::new(Vec::new()));
        let mut app = harness::app();
        let cx = harness::open(&mut app, crumb(&renamed, None));
        let button = harness::node(cx, Role::Button, "Rename: Add a retry");
        harness::click(harness::middle(&button), cx);
        harness::keys("enter", cx);
        assert!(renamed.borrow().is_empty());
        harness::node(cx, Role::Button, "Rename: Add a retry");
    }

    /// An emptied title isn't kept on Enter, says so, and the message goes once something is typed.
    #[test]
    fn says_an_emptied_title_is_not_kept() {
        let renamed = Rc::new(RefCell::new(Vec::new()));
        let mut app = harness::app();
        let cx = harness::open(&mut app, crumb(&renamed, None));
        let button = harness::node(cx, Role::Button, "Rename: Add a retry");
        harness::click(harness::middle(&button), cx);
        for _ in 0..TITLE.len() {
            harness::keys("backspace", cx);
        }
        harness::keys("enter", cx);
        assert!(
            harness::nodes(cx)
                .iter()
                .any(|n| n.node.role() == Role::Alert)
        );
        harness::typed("x", cx);
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|n| n.node.role() != Role::Alert)
        );
        assert!(renamed.borrow().is_empty());
    }

    /// Escape puts the title back, the blur after it keeping nothing.
    #[test]
    fn puts_the_title_back_on_escape() {
        let renamed = Rc::new(RefCell::new(Vec::new()));
        let editing = Rc::new(RefCell::new(Vec::new()));
        let mut app = harness::app();
        let cx = harness::open(&mut app, crumb(&renamed, Some(editing.clone())));
        let button = harness::node(cx, Role::Button, "Rename: Add a retry");
        harness::click(harness::middle(&button), cx);
        harness::typed("Something else", cx);
        harness::keys("escape", cx);
        assert!(renamed.borrow().is_empty());
        assert_eq!(*editing.borrow(), [true, false]);
        harness::node(cx, Role::Button, "Rename: Add a retry");
    }

    /// Renamed to what didn't go through, it opens on that, there to send again; the title itself keeps nothing.
    #[test]
    fn opens_on_the_title_that_didnt_go_through() {
        let renamed = Rc::new(RefCell::new(Vec::new()));
        let mut app = harness::app();
        let said = renamed.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let said = said.clone();
            BackCrumb::new("crumb", "Kestrel", |_, _| {})
                .props(BackCrumbProps {
                    to: "Kestrel".into(),
                    title: Some(TITLE.into()),
                    unsent: Some("Retry twice".into()),
                    ..BackCrumbProps::default()
                })
                .on_rename(move |title, _, _| said.borrow_mut().push(title.to_string()))
                .into_any_element()
        });
        let button = harness::node(cx, Role::Button, "Rename: Add a retry");
        harness::click(harness::middle(&button), cx);
        assert_eq!(field(cx).node.value(), Some("Retry twice"));
        harness::keys("enter", cx);
        assert_eq!(*renamed.borrow(), ["Retry twice"]);
    }
}
