//! `setup/Runnables`: what a project runs, kept by the person (ADR-044): adding something more to run, three ways
//! (typing its command, picking from the repository's `package.json` scripts, or asking the coordinator to work it
//! out); changing one; and the whole list, in the person's order, the first its default, to reorder by dragging, edit
//! and remove. Each is a dialog the consumer mounts to open (`AddRunnable`, `EditRunnable`, `Runnables`), the list
//! itself (`RunnableList`) on a page of the project's settings or in the dialog.
//!
//! `EmptyState` (`setup/EmptyState`) is another session's and isn't ported: [`empty`] stands in for it, drawn on its
//! own module as it renders, until it lands. `AddWay` and `RunFrom` are `chrome/RunButton`'s types, which another
//! area's crate can't be imported for: they are written here as the web writes them (`RunButton.tsx`, lines 33–36).

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    css::{Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonVariant, CheckItem, CheckList, Dialog, Field, FormRow, Heading, HeadingLevel,
        IconButton, IconButtonSize, IconButtonTone, LinkButton, Problem, Segmented,
        SegmentedOption, Select, SelectOption, Spinner, SpinnerSize,
    },
};
use althar_words::{
    types::{
        AddRunnableText, EditRunnableText, KitSetupRunnableListKind, RunnableListText,
        RunnablesText,
    },
    words,
};
use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/Runnables/Runnables.module.css");
static EMPTY: Module = Module::new("setup/EmptyState/EmptyState.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnTyped = Rc<dyn Fn(&Typed, &mut Window, &mut App)>;
type OnIds = Rc<dyn Fn(&[SharedString], &mut Window, &mut App)>;
type OnChanged = Rc<dyn Fn(&Changed, &mut Window, &mut App)>;

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// How something to run is added (`chrome/RunButton`'s `AddWay`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AddWay {
    #[default]
    Type,
    Scripts,
    Ask,
}

impl AddWay {
    fn as_str(self) -> &'static str {
        match self {
            AddWay::Type => "type",
            AddWay::Scripts => "scripts",
            AddWay::Ask => "ask",
        }
    }

    fn from_value(value: &str) -> AddWay {
        match value {
            "scripts" => AddWay::Scripts,
            "ask" => AddWay::Ask,
            _ => AddWay::Type,
        }
    }
}

/// Who said how one runs (`chrome/RunButton`'s `RunFrom`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunFrom {
    #[default]
    Repository,
    Person,
    Coordinator,
    Agent,
}

/// A script in the project's `package.json` files, not kept yet.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PickableScript {
    pub id: SharedString,
    /// The command that runs it from its repository's root.
    pub command: SharedString,
    /// What the script itself says.
    pub body: SharedString,
    /// Its repository, said where the project has more than one.
    pub repository: Option<SharedString>,
}

/// One of what the project runs, as the list shows it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListedRunnable {
    pub id: SharedString,
    pub name: Option<SharedString>,
    pub command: SharedString,
    /// Where it runs and who said how, in a line: althar · Added by you.
    pub about: SharedString,
    /// Who said how it runs: in a long list, a way to find the person's own.
    pub from: Option<RunFrom>,
}

/// What is typed, to add.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    pub name: Option<String>,
    pub command: String,
    pub repository: Option<String>,
}

/// What is changed, to save: a `None` command keeps it its repository's own way.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    pub name: Option<String>,
    pub command: Option<String>,
    pub repository: String,
}

/// Who said how each runs, as a long list sorts them out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    All,
    Person,
    Repository,
    Agents,
}

impl RunKind {
    fn as_str(self) -> &'static str {
        match self {
            RunKind::All => "all",
            RunKind::Person => "person",
            RunKind::Repository => "repository",
            RunKind::Agents => "agents",
        }
    }

    fn from_value(value: &str) -> RunKind {
        match value {
            "person" => RunKind::Person,
            "repository" => RunKind::Repository,
            "agents" => RunKind::Agents,
            _ => RunKind::All,
        }
    }
}

/// The kind a row is of; `None` where it doesn't say who added it.
pub fn kind_of(from: Option<RunFrom>) -> Option<RunKind> {
    match from? {
        RunFrom::Coordinator | RunFrom::Agent => Some(RunKind::Agents),
        RunFrom::Person => Some(RunKind::Person),
        RunFrom::Repository => Some(RunKind::Repository),
    }
}

/// Past this many, the list is long: it can be searched and sorted by who added each, and shows this many until asked
/// for all.
pub const LONG_LIST: usize = 8;

/// A row being dragged: the rows as they stood when it was picked up, how far it has come, and where it would land.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragged {
    /// Which pointer picked it up.
    pub pointer: usize,
    pub from: usize,
    /// Where the pointer went down.
    pub y: f32,
    /// Where each row stood: its top and its height.
    pub rows: Vec<(f32, f32)>,
    pub dy: f32,
    pub to: usize,
    /// It has gone far enough to be a drag, not a press.
    pub lifted: bool,
}

/// How far a row dragged has come, the pointer at `y`, its edges within the list; and where it would land: past each
/// row whose middle its edge has reached.
pub fn follow(dragged: &Dragged, y: f32) -> (f32, usize) {
    let (Some(first), Some(last), Some(it)) = (
        dragged.rows.first(),
        dragged.rows.last(),
        dragged.rows.get(dragged.from),
    ) else {
        return (0., dragged.from);
    };
    let low = first.0 - it.0;
    let high = last.0 + last.1 - (it.0 + it.1);
    let dy = (y - dragged.y).max(low).min(high);
    let top = it.0 + dy;
    let from = dragged.from;
    let to = dragged
        .rows
        .iter()
        .enumerate()
        .filter(|(at, row)| {
            let middle = row.0 + row.1 / 2.;
            if *at < from {
                middle <= top
            } else {
                *at > from && middle <= top + it.1
            }
        })
        .count();
    (dy, to)
}

/// The ids, the one at `from` moved to `to`.
pub fn moved(ids: &[SharedString], from: usize, to: usize) -> Vec<SharedString> {
    let rest: Vec<SharedString> = ids
        .iter()
        .enumerate()
        .filter(|(at, _)| *at != from)
        .map(|(_, id)| id.clone())
        .collect();
    let to = to.min(rest.len());
    let mut next: Vec<SharedString> = rest[..to].to_vec();
    next.extend(ids.iter().skip(from).take(1).cloned());
    next.extend(rest[to..].iter().cloned());
    next
}

/// Where a row shows while another is dragged: that one where it would land, each it passed a place along.
pub fn place_of(at: usize, from: usize, to: usize) -> usize {
    if at == from {
        to
    } else if from < at && at <= to {
        at - 1
    } else if to <= at && at < from {
        at + 1
    } else {
        at
    }
}

/// `EmptyState`, as a card: a mark, what will be here and how it gets here. A stand-in (the module's doc).
fn empty(
    id: &ElementId,
    title: &'static str,
    line: &'static str,
    level: HeadingLevel,
) -> AnyElement {
    el(&EMPTY, "empty card")
        .tag("section")
        .on(div()
            .id(sub(id, "none"))
            .role(Role::Region)
            .aria_label(title))
        .observed()
        .child(
            el(&EMPTY, "glyph")
                .tag("span")
                .element(Icon::new(IconName::Play).size(17.)),
        )
        .child(
            el(&EMPTY, "words")
                .child(el(&EMPTY, "title").styling(Heading::new(
                    sub(id, "none-title"),
                    level,
                    title,
                )))
                .child(el(&EMPTY, "line").tag("p").text(line)),
        )
        .into_any_element()
}

fn level_of(rank: Option<u8>) -> HeadingLevel {
    match rank {
        Some(1) => HeadingLevel::H1,
        Some(2) => HeadingLevel::H2,
        Some(4) => HeadingLevel::H4,
        Some(5) => HeadingLevel::H5,
        Some(6) => HeadingLevel::H6,
        _ => HeadingLevel::H3,
    }
}

/// The repositories as a select's options.
fn repository_options(repositories: &[SharedString]) -> Vec<SelectOption> {
    repositories
        .iter()
        .map(|one| SelectOption {
            value: one.clone(),
            label: one.clone(),
            disabled: false,
        })
        .collect()
}

/// Whether `one` has every word of what is typed in its command, body or repository.
pub fn script_matches(one: &PickableScript, find: &str) -> bool {
    format!(
        "{} {} {}",
        one.command,
        one.body,
        one.repository.as_deref().unwrap_or("")
    )
    .to_lowercase()
    .contains(&find.trim().to_lowercase())
}

/* ---- adding one ---- */

/// What a story's JSON gives `AddRunnable` beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddRunnableProps {
    /// The way it opens on.
    pub way: AddWay,
    /// The project's repositories, by name: a choice of where it runs, where there are several.
    pub repositories: Vec<SharedString>,
    /// The scripts not kept yet; `None` while they are read.
    pub scripts: Option<Vec<PickableScript>>,
    /// Keeping what was typed or picked: the ask waits on nothing.
    pub busy: bool,
    pub error: Option<SharedString>,
}

/// What the dialog keeps while it is open.
#[derive(Clone, Debug)]
struct Adding {
    way: AddWay,
    command: SharedString,
    name: SharedString,
    repository: Option<SharedString>,
    find: SharedString,
    picked: Vec<SharedString>,
}

/// Whether adding can go ahead for what is typed or picked.
pub fn add_ready(way: AddWay, command: &str, picked: usize) -> bool {
    match way {
        AddWay::Type => !command.trim().is_empty(),
        AddWay::Scripts => picked > 0,
        AddWay::Ask => true,
    }
}

/// The name a person typed, or `None` where there is none.
pub fn named(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty()).then(|| typed.to_string())
}

/// What a project runs, to add one: typed, picked from its scripts, or asked of the coordinator.
#[derive(IntoElement)]
pub struct AddRunnable {
    id: ElementId,
    props: AddRunnableProps,
    on_add: Option<OnTyped>,
    on_add_scripts: Option<OnIds>,
    on_ask: Option<Then>,
    on_close: Option<Then>,
}

impl AddRunnable {
    pub fn new(id: impl Into<ElementId>, props: AddRunnableProps) -> AddRunnable {
        AddRunnable {
            id: id.into(),
            props,
            on_add: None,
            on_add_scripts: None,
            on_ask: None,
            on_close: None,
        }
    }

    /// Adds one typed in.
    pub fn on_add(mut self, on: impl Fn(&Typed, &mut Window, &mut App) + 'static) -> AddRunnable {
        self.on_add = Some(Rc::new(on));
        self
    }

    /// Adds the scripts picked, by id.
    pub fn on_add_scripts(
        mut self,
        on: impl Fn(&[SharedString], &mut Window, &mut App) + 'static,
    ) -> AddRunnable {
        self.on_add_scripts = Some(Rc::new(on));
        self
    }

    /// Asks the coordinator to work out what the project runs: in its composer, for the person to send.
    pub fn on_ask(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddRunnable {
        self.on_ask = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddRunnable {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for AddRunnable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t: AddRunnableText = words().kit.setup.add_runnable;
        let id = self.id;
        let props = self.props;
        let state = window.use_keyed_state((id.clone(), "adding"), cx, |_, _| Adding {
            way: props.way,
            command: SharedString::default(),
            name: SharedString::default(),
            repository: props.repositories.first().cloned(),
            find: SharedString::default(),
            picked: Vec::new(),
        });
        let now = state.read(cx).clone();
        let scripts = props.scripts.clone();
        let found: Vec<&PickableScript> = scripts
            .iter()
            .flatten()
            .filter(|one| script_matches(one, &now.find))
            .collect();
        let count = if now.way == AddWay::Scripts {
            now.picked.len()
        } else {
            1
        };
        let ready = add_ready(now.way, &now.command, now.picked.len());
        // Asking hands the words to the coordinator's composer at once; only keeping one waits.
        let waiting = props.busy && now.way != AddWay::Ask;
        let on_close = self.on_close;
        let close = move |window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_close {
                on(window, cx);
            }
        };
        let submit = {
            let (state, on_add, on_add_scripts, on_ask) =
                (state.clone(), self.on_add, self.on_add_scripts, self.on_ask);
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let now = state.read(cx).clone();
                if !add_ready(now.way, &now.command, now.picked.len()) || waiting {
                    return;
                }
                match now.way {
                    AddWay::Type => {
                        if let Some(on) = &on_add {
                            on(
                                &Typed {
                                    name: named(&now.name),
                                    command: now.command.trim().to_string(),
                                    repository: now.repository.as_ref().map(|one| one.to_string()),
                                },
                                window,
                                cx,
                            );
                        }
                    }
                    AddWay::Scripts => {
                        if let Some(on) = &on_add_scripts {
                            on(&now.picked, window, cx);
                        }
                    }
                    AddWay::Ask => {
                        if let Some(on) = &on_ask {
                            on(window, cx);
                        }
                    }
                }
            })
        };

        let cancel = {
            let close = close.clone();
            Button::new(sub(&id, "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| close(window, cx))
        };
        let add = Button::new(
            sub(&id, "add"),
            if now.way == AddWay::Ask {
                t.ask.to_string()
            } else {
                t.add(count as f64)
            },
        )
        .variant(ButtonVariant::Ink)
        .submit(true)
        .disabled(!ready)
        .busy(waiting);

        let mut stack = el(&STYLES, "stack").element(
            Segmented::new(
                sub(&id, "way"),
                [AddWay::Type, AddWay::Scripts, AddWay::Ask]
                    .into_iter()
                    .map(|way| {
                        SegmentedOption::new(
                            way.as_str(),
                            match way {
                                AddWay::Type => t.ways.r#type,
                                AddWay::Scripts => t.ways.scripts,
                                AddWay::Ask => t.ways.ask,
                            },
                        )
                    })
                    .collect(),
                Some(now.way.as_str().into()),
            )
            .label(t.way)
            .on_change({
                let state = state.clone();
                move |value, window, cx| {
                    state.update(cx, |kept, _| kept.way = AddWay::from_value(&value));
                    window.refresh();
                }
            }),
        );

        match now.way {
            AddWay::Type => {
                let command = Field::new(sub(&id, "command"))
                    .default_value(now.command.to_string())
                    .placeholder(t.command_placeholder)
                    .on_change({
                        let state = state.clone();
                        move |value, window, cx| {
                            let value = value.clone();
                            // Only what it turns on or off needs the dialog drawn again.
                            let flips = state.update(cx, |kept, _| {
                                let was = !kept.command.trim().is_empty();
                                kept.command = value;
                                was != !kept.command.trim().is_empty()
                            });
                            if flips {
                                window.refresh();
                            }
                        }
                    });
                let name = Field::new(sub(&id, "name"))
                    .default_value(now.name.to_string())
                    .placeholder(t.name_placeholder)
                    .on_change({
                        let state = state.clone();
                        move |value, _, cx| {
                            let value = value.clone();
                            state.update(cx, |kept, _| kept.name = value);
                        }
                    });
                let mut rows = el(&STYLES, "rows")
                    .element(
                        FormRow::new(
                            sub(&id, "command-row"),
                            t.command,
                            el(&STYLES, "wide").styling(command),
                        )
                        .note(t.command_note),
                    )
                    .element(
                        FormRow::new(
                            sub(&id, "name-row"),
                            t.name,
                            el(&STYLES, "wide").styling(name),
                        )
                        .note(t.name_note),
                    );
                if props.repositories.len() > 1 {
                    rows = rows.element(FormRow::new(
                        sub(&id, "repository-row"),
                        t.repository,
                        // `display: inline-flex`: as wide as its words, not the row's.
                        div().flex().child(
                            Select::new(
                                sub(&id, "repository"),
                                repository_options(&props.repositories),
                                now.repository.clone(),
                            )
                            .on_change({
                                let state = state.clone();
                                move |value, window, cx| {
                                    state.update(cx, |kept, _| kept.repository = Some(value));
                                    window.refresh();
                                }
                            }),
                        ),
                    ));
                }
                stack = stack.child(rows);
            }
            AddWay::Scripts => match &scripts {
                None => {
                    stack = stack.child(
                        el(&STYLES, "quiet")
                            .tag("p")
                            .element(Spinner::new(sub(&id, "reading")).size(SpinnerSize::Small))
                            .text(t.reading),
                    );
                }
                Some(all) if all.is_empty() => {
                    stack = stack.child(el(&STYLES, "quiet").tag("p").text(t.no_scripts));
                }
                Some(all) => {
                    let find_label = t.find(all.len() as f64);
                    let items: Vec<CheckItem> = found
                        .iter()
                        .map(|one| CheckItem {
                            id: one.id.clone(),
                            label: format!(
                                "{} · {}{}",
                                one.command,
                                one.body,
                                one.repository
                                    .as_ref()
                                    .map(|repository| format!(" · {repository}"))
                                    .unwrap_or_default()
                            )
                            .into(),
                        })
                        .collect();
                    stack = stack
                        .element(
                            Field::new(sub(&id, "find"))
                                .aria_label(find_label.clone())
                                .placeholder(find_label)
                                .default_value(now.find.to_string())
                                .on_change({
                                    let state = state.clone();
                                    move |value, window, cx| {
                                        let value = value.clone();
                                        state.update(cx, |kept, _| kept.find = value);
                                        window.refresh();
                                    }
                                }),
                        )
                        .child(
                            el(&STYLES, "scroll").element(
                                CheckList::new(sub(&id, "scripts"), items, now.picked.clone())
                                    .label(t.scripts)
                                    .on_change({
                                        let state = state.clone();
                                        move |picked, window, cx| {
                                            state.update(cx, |kept, _| kept.picked = picked);
                                            window.refresh();
                                        }
                                    }),
                            ),
                        );
                }
            },
            AddWay::Ask => {
                stack = stack.child(el(&STYLES, "quiet").tag("p").text(t.ask_about));
            }
        }
        if let Some(error) = props.error.clone() {
            stack = stack.element(Problem::new(sub(&id, "error"), error));
        }

        Dialog::new(id.clone(), t.title, close)
            .description(t.description)
            .width(600.)
            .on_submit({
                let submit = submit.clone();
                move |window, cx| submit(window, cx)
            })
            .actions([cancel.into_any_element(), add.into_any_element()])
            .child(stack)
    }
}

/* ---- changing one ---- */

/// What a story's JSON gives `EditRunnable` beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditRunnableProps {
    pub name: Option<SharedString>,
    pub command: SharedString,
    /// It is its repository's own way to run, with no command of its own.
    pub own: bool,
    pub from: RunFrom,
    /// The repository it runs in.
    pub repository: SharedString,
    /// The project's, where there are several to move it to.
    pub repositories: Vec<SharedString>,
    pub busy: bool,
    pub error: Option<SharedString>,
}

/// What the edit dialog keeps while it is open.
#[derive(Clone, Debug)]
struct Editing {
    name: SharedString,
    command: SharedString,
    repository: SharedString,
}

/// The command to save: its own way stays its own unless its command is changed.
pub fn kept_command(own: bool, command: &str, running: &str) -> Option<String> {
    if own && command.trim() == running {
        None
    } else {
        Some(command.trim().to_string())
    }
}

/// Changing one the person added: its name and command; or removing it.
#[derive(IntoElement)]
pub struct EditRunnable {
    id: ElementId,
    props: EditRunnableProps,
    on_save: Option<OnChanged>,
    on_remove: Option<Then>,
    on_close: Option<Then>,
}

impl EditRunnable {
    pub fn new(id: impl Into<ElementId>, props: EditRunnableProps) -> EditRunnable {
        EditRunnable {
            id: id.into(),
            props,
            on_save: None,
            on_remove: None,
            on_close: None,
        }
    }

    /// Saves it; a `None` command keeps it its repository's own way.
    pub fn on_save(
        mut self,
        on: impl Fn(&Changed, &mut Window, &mut App) + 'static,
    ) -> EditRunnable {
        self.on_save = Some(Rc::new(on));
        self
    }

    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> EditRunnable {
        self.on_remove = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> EditRunnable {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for EditRunnable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t: EditRunnableText = words().kit.setup.edit_runnable;
        let id = self.id;
        let props = self.props;
        let state = window.use_keyed_state((id.clone(), "editing"), cx, |_, _| Editing {
            name: props.name.clone().unwrap_or_default(),
            command: props.command.clone(),
            repository: props.repository.clone(),
        });
        let now = state.read(cx).clone();
        let on_close = self.on_close;
        let close = move |window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_close {
                on(window, cx);
            }
        };
        let busy = props.busy;
        let save = {
            let (state, on_save, own, running) = (
                state.clone(),
                self.on_save,
                props.own,
                props.command.clone(),
            );
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let now = state.read(cx).clone();
                if now.command.trim().is_empty() || busy {
                    return;
                }
                if let Some(on) = &on_save {
                    on(
                        &Changed {
                            name: named(&now.name),
                            command: kept_command(own, &now.command, &running),
                            repository: now.repository.to_string(),
                        },
                        window,
                        cx,
                    );
                }
            })
        };
        let on_remove = self.on_remove;
        let actions = [
            Button::new(sub(&id, "remove"), t.remove)
                .variant(ButtonVariant::Danger)
                .icon(IconName::Close)
                .class(&STYLES, "remove")
                .on_click(move |_, window, cx| {
                    if let Some(on) = &on_remove {
                        on(window, cx);
                    }
                })
                .into_any_element(),
            Button::new(sub(&id, "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click({
                    let close = close.clone();
                    move |_, window, cx| close(window, cx)
                })
                .into_any_element(),
            Button::new(sub(&id, "save"), t.save)
                .variant(ButtonVariant::Ink)
                .submit(true)
                .disabled(now.command.trim().is_empty())
                .busy(busy)
                .into_any_element(),
        ];

        let name = Field::new(sub(&id, "name"))
            .default_value(now.name.to_string())
            .placeholder(t.name_placeholder)
            .on_change({
                let state = state.clone();
                move |value, _, cx| {
                    let value = value.clone();
                    state.update(cx, |kept, _| kept.name = value);
                }
            });
        let command = Field::new(sub(&id, "command"))
            .default_value(now.command.to_string())
            .on_change({
                let state = state.clone();
                move |value, window, cx| {
                    let value = value.clone();
                    state.update(cx, |kept, _| kept.command = value);
                    window.refresh();
                }
            });
        let from = match props.from {
            RunFrom::Repository => t.from.repository,
            RunFrom::Coordinator => t.from.coordinator,
            RunFrom::Person => t.from.person,
            RunFrom::Agent => t.from.agent,
        };
        let mut rows = el(&STYLES, "rows")
            .element(FormRow::new(
                sub(&id, "name-row"),
                t.name,
                el(&STYLES, "wide").styling(name),
            ))
            .element(
                FormRow::new(
                    sub(&id, "command-row"),
                    t.command,
                    el(&STYLES, "wide").styling(command),
                )
                .note(if props.own { t.own } else { from }),
            );
        if props.repositories.len() > 1 {
            rows = rows.element(FormRow::new(
                sub(&id, "repository-row"),
                t.repository,
                // `display: inline-flex`: as wide as its words, not the row's.
                div().flex().child(
                    Select::new(
                        sub(&id, "repository"),
                        repository_options(&props.repositories),
                        Some(now.repository.clone()),
                    )
                    .on_change({
                        let state = state.clone();
                        move |value, window, cx| {
                            state.update(cx, |kept, _| kept.repository = value);
                            window.refresh();
                        }
                    }),
                ),
            ));
        }

        let label = props.name.clone().unwrap_or_else(|| props.command.clone());
        let mut dialog = Dialog::new(id.clone(), t.title(&label), close)
            .width(600.)
            .on_submit({
                let save = save.clone();
                move |window, cx| save(window, cx)
            })
            .actions(actions)
            .child(rows);
        if let Some(error) = props.error.clone() {
            dialog = dialog.child(Problem::new(sub(&id, "error"), error));
        }
        dialog
    }
}

/* ---- the whole list ---- */

/// The words a list says, from the list's own or from its dialog's (which has the same ones).
#[derive(Clone)]
struct ListWords {
    default: &'static str,
    make_default: &'static str,
    move_keys: &'static str,
    empty: &'static str,
    empty_line: &'static str,
    kinds: &'static str,
    kind: KitSetupRunnableListKind,
    show_fewer: &'static str,
    none_found: &'static str,
    clear: &'static str,
    grip: Rc<dyn Fn(&str) -> String>,
    edit: Rc<dyn Fn(&str) -> String>,
    remove: Rc<dyn Fn(&str) -> String>,
    find: Rc<dyn Fn(usize) -> String>,
    show_all: Rc<dyn Fn(usize) -> String>,
}

impl From<RunnableListText> for ListWords {
    fn from(t: RunnableListText) -> ListWords {
        ListWords {
            default: t.default,
            make_default: t.make_default,
            move_keys: t.move_keys,
            empty: t.empty,
            empty_line: t.empty_line,
            kinds: t.kinds,
            kind: t.kind,
            show_fewer: t.show_fewer,
            none_found: t.none_found,
            clear: t.clear,
            grip: Rc::new(move |label| t.r#move(label)),
            edit: Rc::new(move |label| t.edit(label)),
            remove: Rc::new(move |label| t.remove(label)),
            find: Rc::new(move |n| t.find(n as f64)),
            show_all: Rc::new(move |n| t.show_all(n as f64)),
        }
    }
}

impl From<RunnablesText> for ListWords {
    fn from(t: RunnablesText) -> ListWords {
        ListWords {
            default: t.default,
            make_default: t.make_default,
            move_keys: t.move_keys,
            empty: t.empty,
            empty_line: t.empty_line,
            kinds: t.kinds,
            kind: t.kind,
            show_fewer: t.show_fewer,
            none_found: t.none_found,
            clear: t.clear,
            grip: Rc::new(move |label| t.r#move(label)),
            edit: Rc::new(move |label| t.edit(label)),
            remove: Rc::new(move |label| t.remove(label)),
            find: Rc::new(move |n| t.find(n as f64)),
            show_all: Rc::new(move |n| t.show_all(n as f64)),
        }
    }
}

/// What a story's JSON gives the list beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunnableListProps {
    /// What the project runs, in its order: the first is its default.
    pub runnables: Vec<ListedRunnable>,
    /// What went wrong ordering or removing one.
    pub error: Option<SharedString>,
    /// The rank of the heading that says there is nothing yet.
    pub heading_level: Option<u8>,
}

/// What the list keeps across frames.
#[derive(Clone, Debug, Default)]
struct Kept {
    find: SharedString,
    /// Makes a new field of the search, to empty it.
    cleared: usize,
    kind: Option<RunKind>,
    all: bool,
    /// The order it was put in shows until the list it is given changes, or says what went wrong.
    put: Option<(String, Vec<SharedString>)>,
    /// The row picked up, until it is let go.
    dragged: Option<Dragged>,
}

/// Moves the row at the first place to the second.
type Order = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

/// Where each row in sight stands, as last drawn.
type Rows = Rc<RefCell<Vec<Bounds<Pixels>>>>;

/// Picks up the row at `from` as the pointer goes down at `y`.
fn pick_up(kept: &Entity<Kept>, rows: &Rows, from: usize, y: f32, cx: &mut App) {
    let rows: Vec<(f32, f32)> = rows
        .borrow()
        .iter()
        .map(|bounds| (bounds.top().into(), bounds.size.height.into()))
        .collect();
    kept.update(cx, |kept, cx| {
        kept.dragged = Some(Dragged {
            pointer: 0,
            from,
            y,
            rows,
            dy: 0.,
            to: from,
            lifted: false,
        });
        cx.notify();
    });
}

/// While a row is held: the window's moves carry it, its release drops it where it would land, and Escape puts it back
/// where it was, leaving a dialog around it open.
fn held(kept: &Entity<Kept>, order: Order, window: &mut Window, cx: &mut App) {
    window.on_mouse_event({
        let kept = kept.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let held = event.pressed_button == Some(MouseButton::Left);
            kept.update(cx, |kept, cx| {
                let Some(dragged) = &mut kept.dragged else {
                    return;
                };
                if !held {
                    // Its release was missed: it goes back where it was.
                    kept.dragged = None;
                } else {
                    let (dy, to) = follow(dragged, event.position.y.into());
                    dragged.dy = dy;
                    dragged.to = to;
                    dragged.lifted |= dy.abs() > 3.;
                }
                cx.notify();
            });
            window.refresh();
        }
    });
    window.on_mouse_event({
        let kept = kept.clone();
        move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                return;
            }
            let Some(dragged) = kept.update(cx, |kept, cx| {
                cx.notify();
                kept.dragged.take()
            }) else {
                return;
            };
            let to = follow(&dragged, event.position.y.into()).1;
            order(dragged.from, to, window, cx);
            window.refresh();
        }
    });
    window.use_keyed_state(("runnable-escape", kept.entity_id()), cx, |_, cx| {
        let kept = kept.clone();
        cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key != "escape" || kept.read(cx).dragged.is_none() {
                return;
            }
            cx.stop_propagation();
            kept.update(cx, |kept, cx| {
                kept.dragged = None;
                cx.notify();
            });
            window.refresh();
        })
    });
}

/// What the project runs, in the person's order, the first its default: dragged into another order by a row's grip or
/// its words, or moved with the arrow keys on its grip; made the default, changed or removed from its row. On a page
/// of the project's settings, or in the dialog with the whole list.
#[derive(IntoElement)]
pub struct RunnableList {
    id: ElementId,
    props: RunnableListProps,
    words: ListWords,
    on_order: Option<OnIds>,
    on_default: Option<Named>,
    on_edit: Option<Named>,
    on_remove: Option<Named>,
}

impl RunnableList {
    pub fn new(id: impl Into<ElementId>, props: RunnableListProps) -> RunnableList {
        RunnableList {
            id: id.into(),
            props,
            words: words().kit.setup.runnable_list.into(),
            on_order: None,
            on_default: None,
            on_edit: None,
            on_remove: None,
        }
    }

    /// Puts them in a new order, every one by id: the first is the default.
    pub fn on_order(
        mut self,
        on: impl Fn(&[SharedString], &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_order = Some(Rc::new(on));
        self
    }

    /// Makes one the default: first in the list.
    pub fn on_default(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_default = Some(Rc::new(on));
        self
    }

    pub fn on_edit(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_edit = Some(Rc::new(on));
        self
    }

    pub fn on_remove(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RunnableList {
        self.on_remove = Some(Rc::new(on));
        self
    }

    /// The words of the dialog the list is in, which are the list's own.
    fn said_by(mut self, words: ListWords) -> RunnableList {
        self.words = words;
        self
    }
}

impl RenderOnce for RunnableList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = self.words;
        let id = self.id;
        let props = self.props;
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        let now = kept.read(cx).clone();

        // The order it was put in shows until the list it is given changes, or says what went wrong.
        let given = props
            .runnables
            .iter()
            .map(|one| one.id.to_string())
            .chain([props.error.as_deref().unwrap_or("").to_string()])
            .collect::<Vec<_>>()
            .join("\n");
        let shown: Vec<&ListedRunnable> = match &now.put {
            Some((was, ids)) if *was == given => ids
                .iter()
                .flat_map(|id| props.runnables.iter().filter(move |one| one.id == *id))
                .collect(),
            _ => props.runnables.iter().collect(),
        };
        let ids: Vec<SharedString> = shown.iter().map(|one| one.id.clone()).collect();
        let long = shown.len() > LONG_LIST;
        // The kinds there are: sorting by who added each is offered where there are two or more.
        let kinds: Vec<RunKind> = [RunKind::Person, RunKind::Repository, RunKind::Agents]
            .into_iter()
            .filter(|kind| shown.iter().any(|one| kind_of(one.from) == Some(*kind)))
            .collect();
        let picked = now
            .kind
            .filter(|kind| kinds.contains(kind))
            .unwrap_or(RunKind::All);
        let sought = now.find.trim().to_lowercase();
        let narrowed = long && (!sought.is_empty() || picked != RunKind::All);
        // Each with where it stands in the whole list: the first is the default, wherever it shows.
        let matching: Vec<(usize, &ListedRunnable)> = shown
            .iter()
            .enumerate()
            .filter(|(_, one)| {
                !narrowed
                    || ((picked == RunKind::All || kind_of(one.from) == Some(picked))
                        && format!(
                            "{} {} {}",
                            one.name.as_deref().unwrap_or(""),
                            one.command,
                            one.about
                        )
                        .to_lowercase()
                        .contains(&sought))
            })
            .map(|(index, one)| (index, *one))
            .collect();
        let listed: Vec<(usize, &ListedRunnable)> = if long && !now.all {
            matching.iter().take(LONG_LIST).copied().collect()
        } else {
            matching.clone()
        };

        let rows: Rows = window
            .use_keyed_state((id.clone(), "rows"), cx, |_, _| Rows::default())
            .read(cx)
            .clone();
        // Drawn as moving once it has gone far enough to be a drag, not a press.
        let moving = now.dragged.clone().filter(|dragged| dragged.lifted);
        let on_order = self.on_order;
        // Moves the row at `from` to `to` among those in sight; only the rows in sight move, so none goes where it
        // can't be seen.
        let order = {
            let (kept, ids, given, shown_count) =
                (kept.clone(), ids.clone(), given.clone(), listed.len());
            Rc::new(
                move |from: usize, to: usize, window: &mut Window, cx: &mut App| {
                    if narrowed || to == from || to >= shown_count {
                        return;
                    }
                    let next = moved(&ids, from, to);
                    kept.update(cx, |kept, _| kept.put = Some((given.clone(), next.clone())));
                    if let Some(on) = &on_order {
                        on(&next, window, cx);
                    }
                    window.refresh();
                },
            )
        };

        let mut out: Vec<AnyElement> = Vec::new();
        if long {
            let find_label = (t.find)(shown.len());
            let find = Field::new(sub(&id, format!("find-{}", now.cleared)))
                .search()
                .aria_label(find_label.clone())
                .placeholder(find_label)
                .default_value(now.find.to_string())
                .on_change({
                    let kept = kept.clone();
                    move |value, window, cx| {
                        let value = value.clone();
                        kept.update(cx, |kept, _| kept.find = value);
                        window.refresh();
                    }
                });
            let mut tools = el(&STYLES, "tools").child(el(&STYLES, "find").styling(find));
            if kinds.len() > 1 {
                tools = tools.element(
                    Segmented::new(
                        sub(&id, "kinds"),
                        [RunKind::All]
                            .into_iter()
                            .chain(kinds.iter().copied())
                            .map(|kind| {
                                SegmentedOption::new(
                                    kind.as_str(),
                                    match kind {
                                        RunKind::All => t.kind.all,
                                        RunKind::Person => t.kind.person,
                                        RunKind::Repository => t.kind.repository,
                                        RunKind::Agents => t.kind.agents,
                                    },
                                )
                            })
                            .collect(),
                        Some(picked.as_str().into()),
                    )
                    .label(t.kinds)
                    .on_change({
                        let kept = kept.clone();
                        move |value, window, cx| {
                            kept.update(cx, |kept, _| {
                                kept.kind = Some(RunKind::from_value(&value))
                            });
                            window.refresh();
                        }
                    }),
                );
            }
            out.push(tools.into_any_element());
        }

        if shown.is_empty() {
            out.push(empty(
                &id,
                t.empty,
                t.empty_line,
                level_of(props.heading_level),
            ));
        } else if listed.is_empty() {
            let kept = kept.clone();
            out.push(
                el(&STYLES, "none")
                    .tag("p")
                    .text(format!("{} ", t.none_found))
                    .inline(LinkButton::new(sub(&id, "clear"), t.clear).on_click(
                        move |_, window, cx| {
                            kept.update(cx, |kept, _| {
                                kept.find = SharedString::default();
                                kept.cleared += 1;
                                kept.kind = None;
                            });
                            window.refresh();
                        },
                    ))
                    .into_any_element(),
            );
        } else {
            rows.borrow_mut().resize(listed.len(), Bounds::default());
            let mut items = Vec::new();
            for (at, (index, one)) in listed.iter().enumerate() {
                let label = one.name.clone().unwrap_or_else(|| one.command.clone());
                let place = moving
                    .as_ref()
                    .map_or(*index, |drag| place_of(at, drag.from, drag.to));
                let lifted = moving.as_ref().is_some_and(|drag| drag.from == at);
                // The one dragged follows the pointer; those it passed make way for it.
                let by = moving.as_ref().map_or(0., |drag| {
                    if lifted {
                        drag.dy
                    } else {
                        (place as f32 - at as f32)
                            * drag.rows.get(drag.from).map_or(0., |row| row.1)
                    }
                });
                let row_id = sub(&id, format!("row-{}", one.id));
                let grip_focus =
                    window.use_keyed_state((row_id.clone(), "grip-focus"), cx, |_, cx| {
                        cx.focus_handle()
                    });
                let grip_focus: FocusHandle = grip_focus.read(cx).clone();
                let grip: AnyElement = if narrowed {
                    // Searched or sorted, the list isn't in its order: nothing to drag until it is.
                    el(&STYLES, "gripless").tag("span").into_any_element()
                } else {
                    el(&STYLES, "grip")
                        .styling(
                            IconButton::new(sub(&row_id, "grip"), IconName::Grip, (t.grip)(&label))
                                .size(IconButtonSize::Small)
                                .kbd(t.move_keys)
                                .tooltip_shut(now.dragged.is_some())
                                .track_focus(&grip_focus),
                        )
                        .into_any_element()
                };
                let by_key = {
                    let (order, grip_focus) = (order.clone(), grip_focus.clone());
                    move |event: &gpui_kit::KeyDownEvent, window: &mut Window, cx: &mut App| {
                        if !grip_focus.is_focused(window) {
                            return;
                        }
                        let step: isize = match event.keystroke.key.as_str() {
                            "up" => -1,
                            "down" => 1,
                            _ => return,
                        };
                        cx.stop_propagation();
                        let to = at as isize + step;
                        if to >= 0 {
                            order(at, to as usize, window, cx);
                        }
                    }
                };
                // A row is picked up by its grip or its words, not by its buttons.
                let press = {
                    let (kept, rows) = (kept.clone(), rows.clone());
                    move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                        if !narrowed {
                            window.prevent_default();
                            pick_up(&kept, &rows, at, event.position.y.into(), cx);
                        }
                    }
                };
                let grip: AnyElement = match narrowed {
                    true => grip,
                    false => div()
                        .flex()
                        .on_mouse_down(MouseButton::Left, press.clone())
                        .child(grip)
                        .into_any_element(),
                };
                // Its one column is the words' width, never its longest command's: the web's grid takes nothing from
                // a line that cuts itself short.
                let mut words_el = el(&STYLES, "words")
                    .tag("span")
                    .style("grid-template-columns", "minmax(0, 1fr)")
                    .on(div()
                        .id(sub(&row_id, "words"))
                        .on_mouse_down(MouseButton::Left, press));
                if let Some(name) = &one.name {
                    words_el = words_el.child(el(&STYLES, "name").tag("span").text(name.clone()));
                }
                words_el = words_el.child(
                    el(&STYLES, "line")
                        .tag("span")
                        .child(el(&STYLES, "command").tag("code").text(one.command.clone()))
                        .child(el(&STYLES, "about").tag("span").text(one.about.clone())),
                );
                let default: AnyElement = if place == 0 {
                    el(&STYLES, "default")
                        .tag("span")
                        .text(t.default)
                        .into_any_element()
                } else {
                    let (on, rid) = (self.on_default.clone(), one.id.clone());
                    LinkButton::new(sub(&row_id, "default"), t.make_default)
                        .reveal(true)
                        .on_click(move |_, window, cx| {
                            if let Some(on) = &on {
                                on(&rid, window, cx);
                            }
                        })
                        .into_any_element()
                };
                let (on_edit, rid) = (self.on_edit.clone(), one.id.clone());
                let edit =
                    IconButton::new(sub(&row_id, "edit"), IconName::Pencil, (t.edit)(&label))
                        .size(IconButtonSize::Small)
                        .on_click(move |_, window, cx| {
                            if let Some(on) = &on_edit {
                                on(&rid, window, cx);
                            }
                        });
                let (on_remove, rid) = (self.on_remove.clone(), one.id.clone());
                let remove =
                    IconButton::new(sub(&row_id, "remove"), IconName::Close, (t.remove)(&label))
                        .size(IconButtonSize::Small)
                        .tone(IconButtonTone::Danger)
                        .on_click(move |_, window, cx| {
                            if let Some(on) = &on_remove {
                                on(&rid, window, cx);
                            }
                        });
                let mut item = el(&STYLES, if lifted { "item lifted" } else { "item" })
                    .tag("li")
                    .on(div()
                        .id(row_id.clone())
                        .role(Role::ListItem)
                        .on_key_down(by_key))
                    .observed()
                    .style("position", "relative")
                    .element(grip)
                    .child(words_el)
                    .element(default)
                    .element(edit)
                    .element(remove)
                    .element({
                        let rows = rows.clone();
                        canvas(
                            move |bounds, _, _| {
                                if let Some(row) = rows.borrow_mut().get_mut(at) {
                                    *row = bounds;
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                    });
                if by != 0. {
                    item = item.style("transform", format!("translateY({by}px)"));
                }
                items.push(item);
            }
            let class = match (long, moving.is_some()) {
                (true, true) => "list dense sorting",
                (true, false) => "list dense",
                (false, true) => "list sorting",
                (false, false) => "list",
            };
            out.push(
                el(&STYLES, class)
                    .tag("ol")
                    .on(div().id(sub(&id, "list")).role(Role::List))
                    .observed()
                    .children(items)
                    .into_any_element(),
            );
        }

        if now.dragged.is_some() {
            let (kept, order) = (kept.clone(), order.clone());
            out.push(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, cx| held(&kept, order, window, cx),
                )
                .absolute()
                .size_0()
                .into_any_element(),
            );
        }

        if long && matching.len() > LONG_LIST {
            let kept = kept.clone();
            out.push(
                el(&STYLES, "more")
                    .tag("p")
                    .inline(
                        LinkButton::new(
                            sub(&id, "all"),
                            if now.all {
                                t.show_fewer.to_string()
                            } else {
                                (t.show_all)(matching.len())
                            },
                        )
                        .expanded(now.all)
                        .on_click(move |_, window, cx| {
                            kept.update(cx, |kept, _| kept.all = !kept.all);
                            window.refresh();
                        }),
                    )
                    .into_any_element(),
            );
        }
        if let Some(error) = props.error {
            out.push(Problem::new(sub(&id, "error"), error).into_any_element());
        }
        // The list is a fragment: its parts stand where the consumer puts it.
        let mut fragment = div().flex().flex_col();
        fragment = fragment.children(out);
        fragment
    }
}

/// The whole list, in a dialog: the way to add another under it, and Done.
#[derive(IntoElement)]
pub struct Runnables {
    id: ElementId,
    project: SharedString,
    list: Option<RunnableList>,
    on_add: Option<Then>,
    on_close: Option<Then>,
}

impl Runnables {
    pub fn new(
        id: impl Into<ElementId>,
        project: impl Into<SharedString>,
        list: RunnableList,
    ) -> Runnables {
        Runnables {
            id: id.into(),
            project: project.into(),
            list: Some(list),
            on_add: None,
            on_close: None,
        }
    }

    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Runnables {
        self.on_add = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Runnables {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Runnables {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t: RunnablesText = words().kit.setup.runnables;
        let id = self.id;
        // Focus goes to Done as it opens, not to a grip, whose tooltip would open over the list.
        let done_focus = althar_kit::control::focus_handle(&sub(&id, "done"), window, cx);
        let on_close = self.on_close;
        let close = move |window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_close {
                on(window, cx);
            }
        };
        let on_add = self.on_add;
        let add = Button::new(sub(&id, "add"), t.add)
            .variant(ButtonVariant::Quiet)
            .icon(IconName::Plus)
            .class(&STYLES, "remove")
            .on_click(move |_, window, cx| {
                if let Some(on) = &on_add {
                    on(window, cx);
                }
            });
        let done = Button::new(sub(&id, "done"), t.done)
            .variant(ButtonVariant::Ink)
            .track_focus(&done_focus)
            .on_click({
                let close = close.clone();
                move |_, window, cx| close(window, cx)
            });
        let list = self
            .list
            .take()
            .expect("a list")
            .said_by(ListWords::from(t));
        Dialog::new(id.clone(), t.title(&self.project), close)
            .description(t.description)
            .width(640.)
            .auto_focus(&done_focus)
            .actions([add.into_any_element(), done.into_any_element()])
            .child(list)
    }
}

/// Whether anything was left unread by the module's classes: a test of them.
#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<SharedString> {
        names
            .iter()
            .map(|name| SharedString::from(name.to_string()))
            .collect()
    }

    /// The rows 50 px high, one under the other, as a browser lays them out.
    fn dragged(from: usize, count: usize, y: f32) -> Dragged {
        Dragged {
            pointer: 1,
            from,
            y,
            rows: (0..count).map(|at| (at as f32 * 50., 50.)).collect(),
            dy: 0.,
            to: from,
            lifted: false,
        }
    }

    #[test]
    fn lands_a_row_where_it_is_dropped_the_rest_making_way_and_the_first_the_default() {
        let drag = dragged(0, 3, 25.);
        // Dragged past both, and further: it stays within the list, last.
        let (dy, to) = follow(&drag, 400.);
        assert_eq!((dy, to), (100., 2));
        let moves: Vec<isize> = (0..3)
            .map(|at| {
                let place = place_of(at, 0, to);
                if at == 0 {
                    dy as isize
                } else {
                    (place as isize - at as isize) * 50
                }
            })
            .collect();
        assert_eq!(moves, [100, -50, -50]);
        assert_eq!(place_of(1, 0, to), 0);
        assert_eq!(
            moved(&ids(&["dev", "storybook", "desktop"]), 0, to),
            ids(&["storybook", "desktop", "dev"])
        );
    }

    #[test]
    fn has_the_next_row_make_way_once_it_is_dragged_half_across_it() {
        let drag = dragged(0, 3, 25.);
        assert_eq!(follow(&drag, 45.).1, 0);
        assert_eq!(follow(&drag, 55.).1, 1);
        assert_eq!(place_of(1, 0, 1), 0);
    }

    #[test]
    fn picks_a_row_up_by_its_words_too_and_up_the_list_makes_it_the_default() {
        let drag = dragged(2, 3, 125.);
        let (_, to) = follow(&drag, 20.);
        assert_eq!(to, 0);
        assert_eq!(
            moved(&ids(&["dev", "storybook", "desktop"]), 2, to),
            ids(&["desktop", "dev", "storybook"])
        );
    }

    #[test]
    fn takes_a_press_for_no_move() {
        let drag = dragged(1, 3, 75.);
        let (dy, to) = follow(&drag, 77.);
        assert_eq!(to, 1);
        assert!(dy.abs() <= 3.);
    }

    #[test]
    fn moves_a_row_down_with_the_arrow_on_its_grip() {
        assert_eq!(
            moved(&ids(&["dev", "storybook"]), 0, 1),
            ids(&["storybook", "dev"])
        );
    }

    #[test]
    fn names_it_by_its_command_when_no_name_is_typed() {
        assert_eq!(named("   "), None);
        assert_eq!(named("  Storybook "), Some("Storybook".to_string()));
    }

    #[test]
    fn adds_nothing_before_a_command_is_typed() {
        assert!(!add_ready(AddWay::Type, "   ", 0));
        assert!(add_ready(AddWay::Type, " bun run dev ", 0));
        assert!(!add_ready(AddWay::Scripts, "", 0));
        assert!(add_ready(AddWay::Scripts, "", 2));
        assert!(add_ready(AddWay::Ask, "", 0));
    }

    #[test]
    fn keeps_its_own_way_its_own_unless_its_command_changes() {
        assert_eq!(kept_command(true, " bun run dev ", "bun run dev"), None);
        assert_eq!(
            kept_command(true, "bun run site", "bun run dev"),
            Some("bun run site".to_string())
        );
        assert_eq!(
            kept_command(false, "bun run dev", "bun run dev"),
            Some("bun run dev".to_string())
        );
    }

    #[test]
    fn sorts_by_who_added_each() {
        assert_eq!(kind_of(None), None);
        assert_eq!(kind_of(Some(RunFrom::Coordinator)), Some(RunKind::Agents));
        assert_eq!(kind_of(Some(RunFrom::Agent)), Some(RunKind::Agents));
        assert_eq!(kind_of(Some(RunFrom::Person)), Some(RunKind::Person));
    }

    #[test]
    fn finds_a_script_by_its_command_body_or_repository() {
        let one = PickableScript {
            id: "a".into(),
            command: "bun run storybook".into(),
            body: "storybook dev --port 6006".into(),
            repository: Some("althar-site".into()),
        };
        assert!(script_matches(&one, "6006"));
        assert!(script_matches(&one, " SITE "));
        assert!(!script_matches(&one, "nothing"));
    }

    #[test]
    fn a_row_dragged_by_its_words_past_the_next_is_put_after_it_and_escape_puts_it_back() {
        use std::{cell::RefCell, rc::Rc};

        use gpui_kit::{IntoElement as _, Modifiers, MouseButton, Role, point, px};

        use crate::harness::{app, frame, keys, nodes, open};

        let props: RunnableListProps = serde_json::from_value(serde_json::json!({
            "runnables": [
                { "id": "dev", "command": "bun run dev", "about": "" },
                { "id": "storybook", "command": "bun run storybook", "about": "" },
            ],
        }))
        .expect("the props");
        let ordered = Rc::new(RefCell::new(Vec::<Vec<SharedString>>::new()));
        let mut app = app();
        app.update(gpui_kit::base::init);
        let cx = open(&mut app, {
            let ordered = ordered.clone();
            move |_, _| {
                let ordered = ordered.clone();
                RunnableList::new("list", props.clone())
                    .on_order(move |ids, _, _| ordered.borrow_mut().push(ids.to_vec()))
                    .into_any_element()
            }
        });
        let row = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == Role::ListItem)
                .expect("a row")
                .bounds
        };
        let first = row(cx);
        let from = point(first.left() + px(60.), first.center().y);
        let to = point(from.x, from.y + first.size.height);
        let plain = Modifiers::default();
        let drag = |cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_mouse_down(from, MouseButton::Left, plain);
            frame(cx);
            cx.simulate_mouse_move(to, Some(MouseButton::Left), plain);
            frame(cx);
        };

        drag(cx);
        keys("escape", cx);
        cx.simulate_mouse_up(to, MouseButton::Left, plain);
        frame(cx);
        assert!(ordered.borrow().is_empty());

        drag(cx);
        cx.simulate_mouse_up(to, MouseButton::Left, plain);
        frame(cx);
        assert_eq!(*ordered.borrow(), [ids(&["storybook", "dev"])]);
    }
}
