//! `chrome/TaskMenu`: what you can do with a task as a whole, from its bar, by intent. First what moves it on where it
//! stands (start its plan now or change who does it, make a prototype or a chat a change, mark its draft pull request
//! ready, resume it, reopen it) and what you do with it (rename it, open its folder in an editor, attach a pull
//! request it didn't open). Then where it runs, its own two settings, changed in place, and last what stops or ends
//! it, abandoning grey among the rest until pointed at. Each item is there when its callback is: the consumer gives
//! only those that apply where the task stands. With nothing to offer, there is no button.
//!
//! Every row is one line; what it does shows at the menu's foot while it is highlighted, and is its description.
//! Where the task resolves conflicts otherwise than its project, a dot on the button says so, and its tooltip how.
//!
//! `MoveTask` (the dialog its Runs on opens where the lead's model isn't offered) is [`move_task`].

pub mod move_task;

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Align, Descriptions, Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSegment,
        MenuSegments, MenuSeparator, MenuSwitchItem, MenuTone, Opener, Opening,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
};
use serde::Deserialize;

use crate::chrome_button::ChromeButton;

static STYLES: Module = Module::new("chrome/TaskMenu/TaskMenu.module.css");

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// A handler given what changed.
pub type Given<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// Whether a task's lead resolves conflicts on its own: as its project says, or, otherwise than it, unasked or when
/// asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskConflicts {
    #[default]
    Project,
    On,
    Off,
}

impl TaskConflicts {
    fn value(self) -> &'static str {
        match self {
            TaskConflicts::Project => "project",
            TaskConflicts::On => "on",
            TaskConflicts::Off => "off",
        }
    }

    fn of(value: &str) -> TaskConflicts {
        match value {
            "on" => TaskConflicts::On,
            "off" => TaskConflicts::Off,
            _ => TaskConflicts::Project,
        }
    }
}

/// A place a task can run: the workspace, or one of its workers, with how it stands, greyed where it can't take the
/// task now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskPlaceOption {
    pub value: SharedString,
    pub label: SharedString,
    pub hint: Option<SharedString>,
    pub disabled: bool,
}

/// Where the task moves between Scratch and the board.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShelfTo {
    #[default]
    Scratch,
    Board,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConflictsProps {
    pub choice: TaskConflicts,
    pub project: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AllowEverythingProps {
    pub on: bool,
    pub project: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunsOnProps {
    pub value: SharedString,
    pub places: Vec<TaskPlaceOption>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShelfProps {
    pub to: ShelfTo,
}

/// The words a consumer sets in place of the menu's own (`text`), where they are plain words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskMenuTextOverride {
    pub trigger: Option<SharedString>,
    pub label: Option<SharedString>,
    pub rename: Option<SharedString>,
    /// What opens its folder says of the editor: a file manager shows it rather than opens it.
    #[serde(skip)]
    pub open: Option<SharedString>,
    pub start_now: Option<SharedString>,
    pub hold: Option<SharedString>,
    pub change_team: Option<SharedString>,
    pub make_change: Option<SharedString>,
    pub make_change_about: Option<SharedString>,
    pub mark_ready: Option<SharedString>,
    pub attach: Option<SharedString>,
    pub save_preset: Option<SharedString>,
    pub to_board: Option<SharedString>,
    pub to_scratch: Option<SharedString>,
    pub stop: Option<SharedString>,
    pub resume: Option<SharedString>,
    pub abandon: Option<SharedString>,
    pub abandon_merged_about: Option<SharedString>,
    pub reopen: Option<SharedString>,
    pub conflicts: Option<SharedString>,
    pub conflicts_on: Option<SharedString>,
    pub conflicts_off: Option<SharedString>,
    pub allow_all: Option<SharedString>,
    pub allow_all_about: Option<SharedString>,
    pub allow_all_held: Option<SharedString>,
    pub into: Option<SharedString>,
    pub into_about: Option<SharedString>,
    pub runs_on: Option<SharedString>,
    pub runs_on_about: Option<SharedString>,
}

/// What a story's JSON gives a task menu, beside its handlers (which say which items it has).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskMenuProps {
    /// The branch its work goes into, where it isn't the default: first, said and copied when chosen.
    pub toward: Option<SharedString>,
    /// The editor its folder opens in, by name.
    pub editor: Option<SharedString>,
    /// Its change merged: abandoning it leaves out only the commits after it, and it stays merged.
    pub merged: bool,
    pub conflicts: Option<ConflictsProps>,
    pub allow_everything: Option<AllowEverythingProps>,
    pub runs_on: Option<RunsOnProps>,
    pub shelf: Option<ShelfProps>,
    pub open: Option<bool>,
    pub default_open: bool,
    pub text: TaskMenuTextOverride,
}

/// The handlers a task menu may be given; an item is there when its handler is.
#[derive(Clone, Default)]
pub struct TaskMenuHandlers {
    pub on_rename: Option<Act>,
    pub on_open: Option<Act>,
    pub on_start_now: Option<Act>,
    pub on_hold: Option<Act>,
    pub on_change_team: Option<Act>,
    pub on_make_change: Option<Act>,
    pub on_mark_ready: Option<Act>,
    pub on_attach: Option<Act>,
    pub on_save_preset: Option<Act>,
    pub on_shelf_move: Option<Act>,
    pub on_stop: Option<Act>,
    pub on_resume: Option<Act>,
    pub on_abandon: Option<Act>,
    pub on_reopen: Option<Act>,
    pub on_rules: Option<Act>,
    pub on_conflicts_change: Option<Given<TaskConflicts>>,
    pub on_allow_everything_change: Option<Given<bool>>,
    pub on_runs_on_move: Option<Given<SharedString>>,
    pub on_open_change: Option<Given<bool>>,
}

/// `<TaskMenu … />`.
#[derive(IntoElement)]
pub struct TaskMenu {
    id: ElementId,
    props: TaskMenuProps,
    on: TaskMenuHandlers,
}

impl TaskMenu {
    pub fn new(id: impl Into<ElementId>, props: TaskMenuProps) -> TaskMenu {
        TaskMenu {
            id: id.into(),
            props,
            on: TaskMenuHandlers::default(),
        }
    }

    pub fn handlers(mut self, on: TaskMenuHandlers) -> TaskMenu {
        self.on = on;
        self
    }
}

/// The bar's button, given what the menu says of it as it opens: `aria-expanded` follows the menu (ChromeButton takes it
/// only as a prop).
struct Trigger(ChromeButton);

impl althar_kit::primitives::Presses for Trigger {}

impl Opener for Trigger {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        let button = match opening.expanded {
            Some(expanded) => self.0.expanded(expanded),
            None => self.0,
        };
        button.opening(opening)
    }
}

/// A row's item and the key the groups keep it by.
type Group = Vec<AnyElement>;

fn run(act: &Act) -> impl Fn(althar_kit::primitives::MenuPick, &mut Window, &mut App) + 'static {
    let act = act.clone();
    move |_, window, cx| act(window, cx)
}

impl RenderOnce for TaskMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.task_menu;
        let TaskMenu { id, props, on } = self;
        let said = |over: &Option<SharedString>, own: &'static str| -> SharedString {
            over.clone().unwrap_or_else(|| own.into())
        };
        let o = &props.text;
        // Renaming puts the cursor in the title's field: the menu closing doesn't take focus back to its button.
        // Kept between frames: the menu closes some after the press.
        let renaming = window
            .use_keyed_state((id.clone(), "renaming"), cx, |_, _| {
                Rc::new(Cell::new(false))
            })
            .read(cx)
            .clone();

        // Where its work goes, where that isn't the default branch: copied, as a branch's name is wanted elsewhere.
        let mut into: Group = Vec::new();
        if let Some(toward) = props.toward.clone().filter(|toward| !toward.is_empty()) {
            let copied = toward.clone();
            into.push(
                MenuItem::new(format!("{} {}", said(&o.into, t.into), toward))
                    .content(
                        El::new()
                            .text(format!("{} ", said(&o.into, t.into)))
                            .child(el(&STYLES, "branch").tag("code").text(toward.clone())),
                    )
                    .icon(IconName::Branch)
                    .description(said(&o.into_about, t.into_about))
                    .on_select(move |_, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                            copied.to_string(),
                        ));
                    })
                    .into_any_element(),
            );
        }

        // What moves it on where it stands, then what you do with it.
        let mut work: Group = Vec::new();
        if let Some(act) = &on.on_start_now {
            work.push(
                MenuItem::new(said(&o.start_now, t.start_now))
                    .icon(IconName::Play)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_hold {
            work.push(
                MenuItem::new(said(&o.hold, t.hold))
                    .icon(IconName::Hold)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_change_team {
            work.push(
                MenuItem::new(said(&o.change_team, t.change_team))
                    .icon(IconName::Agents)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_make_change {
            work.push(
                MenuItem::new(said(&o.make_change, t.make_change))
                    .icon(IconName::Pr)
                    .description(said(&o.make_change_about, t.make_change_about))
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_mark_ready {
            work.push(
                MenuItem::new(said(&o.mark_ready, t.mark_ready))
                    .icon(IconName::Pr)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_resume {
            work.push(
                MenuItem::new(said(&o.resume, t.resume))
                    .icon(IconName::Arrow)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_reopen {
            work.push(
                MenuItem::new(said(&o.reopen, t.reopen))
                    .icon(IconName::Corner)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_rename {
            let act = act.clone();
            let renaming = renaming.clone();
            work.push(
                MenuItem::new(said(&o.rename, t.rename))
                    .icon(IconName::Pencil)
                    .on_select(move |_, window, cx| {
                        renaming.set(true);
                        act(window, cx);
                    })
                    .into_any_element(),
            );
        }
        if let (Some(act), Some(editor)) = (&on.on_open, &props.editor) {
            work.push(
                MenuItem::new(o.open.clone().unwrap_or_else(|| t.open(editor).into()))
                    .icon(IconName::External)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_attach {
            work.push(
                MenuItem::new(said(&o.attach, t.attach))
                    .icon(IconName::Clip)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let (Some(shelf), Some(act)) = (&props.shelf, &on.on_shelf_move) {
            let label = match shelf.to {
                ShelfTo::Scratch => said(&o.to_scratch, t.to_scratch),
                ShelfTo::Board => said(&o.to_board, t.to_board),
            };
            work.push(
                MenuItem::new(label)
                    .icon(IconName::Move)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_save_preset {
            work.push(
                MenuItem::new(said(&o.save_preset, t.save_preset))
                    .icon(IconName::List)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }

        // Where it runs: another place moves it there.
        let mut place: Group = Vec::new();
        if let Some(runs_on) = &props.runs_on {
            let current = runs_on.value.clone();
            let move_to = on.on_runs_on_move.clone();
            let mut group = MenuRadioGroup::new(said(&o.runs_on, t.runs_on), current.clone())
                .on_change({
                    let current = current.clone();
                    move |next, window, cx| {
                        if let (true, Some(move_to)) = (next != current, &move_to) {
                            move_to(next, window, cx);
                        }
                    }
                });
            for option in &runs_on.places {
                // The workspace and its workers, marked as Runs on marks them on a plan.
                let lead = Icon::new(if option.value == "workspace" {
                    IconName::House
                } else {
                    IconName::Worker
                })
                .size(13.);
                let mut item = MenuRadioItem::new(option.value.clone(), option.label.clone())
                    .lead(lead)
                    .disabled(option.disabled);
                if let Some(hint) = &option.hint {
                    item = item.hint(hint.clone());
                }
                if option.value != current && !option.disabled {
                    item = item.description(said(&o.runs_on_about, t.runs_on_about));
                }
                group = group.child(item);
            }
            place.push(group.into_any_element());
        }

        // Its own settings, changed in place.
        let mut settings: Group = Vec::new();
        if let Some(conflicts) = &props.conflicts {
            let change = on.on_conflicts_change.clone();
            settings.push(
                MenuSegments::new(
                    said(&o.conflicts, t.conflicts),
                    conflicts.choice.value(),
                    vec![
                        MenuSegment {
                            value: "project".into(),
                            label: t.conflicts_project(conflicts.project).into(),
                            description: None,
                        },
                        MenuSegment {
                            value: "on".into(),
                            label: said(&o.conflicts_on, t.conflicts_on),
                            description: None,
                        },
                        MenuSegment {
                            value: "off".into(),
                            label: said(&o.conflicts_off, t.conflicts_off),
                            description: None,
                        },
                    ],
                )
                .on_change(move |choice, window, cx| {
                    if let Some(change) = &change {
                        change(TaskConflicts::of(&choice), window, cx);
                    }
                })
                .into_any_element(),
            );
        }
        if let Some(allow) = &props.allow_everything {
            let change = on.on_allow_everything_change.clone();
            let mut item = MenuSwitchItem::new(said(&o.allow_all, t.allow_all), allow.on)
                // Its project's switch holds over the task's: turned off in the project's rules, which it opens.
                .held(allow.project)
                .on_checked_change(move |checked, window, cx| {
                    if let Some(change) = &change {
                        change(checked, window, cx);
                    }
                });
            if let Some(rules) = on.on_rules.clone() {
                item = item.on_held(move |window, cx| rules(window, cx));
            }
            item = if allow.project {
                item.note(said(&o.allow_all_held, t.allow_all_held))
            } else {
                item.description(said(&o.allow_all_about, t.allow_all_about))
            };
            settings.push(item.into_any_element());
        }

        // What stops or ends it, last; abandoning grey among the rest until pointed at.
        let mut end: Group = Vec::new();
        if let Some(act) = &on.on_stop {
            end.push(
                MenuItem::new(said(&o.stop, t.stop))
                    .icon(IconName::Hold)
                    .on_select(run(act))
                    .into_any_element(),
            );
        }
        if let Some(act) = &on.on_abandon {
            let mut item = MenuItem::new(said(&o.abandon, t.abandon))
                .icon(IconName::Close)
                .tone(MenuTone::Danger)
                .quiet(true)
                .on_select(run(act));
            if props.merged {
                item = item.description(said(&o.abandon_merged_about, t.abandon_merged_about));
            }
            end.push(item.into_any_element());
        }

        let groups: Vec<Group> = [into, work, place, settings, end]
            .into_iter()
            .filter(|group| !group.is_empty())
            .collect();
        if groups.is_empty() {
            return gpui_kit::div().into_any_element();
        }

        // Said on the button only where the task goes otherwise than its project.
        let differs = props.conflicts.as_ref().is_some_and(|conflicts| {
            conflicts.choice != TaskConflicts::Project
                && (conflicts.choice == TaskConflicts::On) != conflicts.project
        });
        let trigger_label = said(&o.trigger, t.trigger);
        let mut trigger =
            ChromeButton::new((id.clone(), "button"), IconName::More, trigger_label).compact(true);
        if let (true, Some(conflicts)) = (differs, &props.conflicts) {
            trigger = trigger.mark(t.conflicts_hint(conflicts.choice == TaskConflicts::On));
        }

        let mut menu = Menu::new(id, Trigger(trigger), said(&o.label, t.label))
            .align(Align::End)
            .width(280.)
            .descriptions(Descriptions::Foot)
            .return_focus({
                let renaming = renaming.clone();
                move |_| !renaming.replace(false)
            });
        if let Some(open) = props.open {
            menu = menu.open(open);
        }
        menu = menu.default_open(props.default_open);
        if let Some(change) = on.on_open_change.clone() {
            menu = menu.on_open_change(move |open, window, cx| change(open, window, cx));
        }
        for (at, group) in groups.into_iter().enumerate() {
            if at > 0 {
                menu = menu.child(MenuSeparator::new().nth(at));
            }
            for item in group {
                menu = menu.child(item);
            }
        }
        menu.into_any_element()
    }
}

#[cfg(test)]
mod tests;
