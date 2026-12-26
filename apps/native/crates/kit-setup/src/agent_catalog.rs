//! `setup/AgentCatalog`: more agents, by the ACP registry or by a command of the person's own. Registry discovery
//! and saved commands; the host owns execution and compatibility results. Each saved command is a module: how its
//! check stands, and its check, at its end, until it is ready for work. Browse agents opens the registry's agents
//! to connect (`CatalogPicker`), and a command is added or edited in a form of its own.
//!
//! What differs from the web, where the kit can't say it:
//!
//! - **The two buttons at the heading's end** are inline boxes in one line on the web, each on its baseline, which
//!   for the one with an icon is its icon's foot: they stand 1.7px apart in height. Here they are the same line's
//!   inline boxes, laid out by the kit's inline formatting. On a settings page they are two items of its row.
//! - **A new command's id** is `acp-` and a random UUID on the web (`crypto.randomUUID()`); here `acp-` and digits
//!   made of the clock and a count, unique in the app's run, unless the consumer gives its own ([`AgentCatalog::ids`]).
//! - **The form's advanced part** is a `<details>` the browser draws; here a line with a chevron that opens it.
//! - **The picker's field** is an `<input type="search">`; here gpui-base's input inside the module's `.find`.

use std::{
    cell::Cell,
    collections::BTreeMap,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, Live},
    control::focus_handle,
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Button, ButtonSize, ButtonVariant, Dialog, Field, FieldError, HeadingLevel, LineInput,
        Pressable, Problem, ProblemSize, Skeleton, SkeletonShape, VisuallyHidden, Width,
    },
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px,
};
use serde::{Deserialize, Serialize};

use crate::{
    preferences::SettingGroup,
    review_seal::caret,
    said::{Bit, Said},
    setting_parts::{SettingItem, SettingItems, in_settings_page},
};

static STYLES: Module = Module::new("setup/AgentCatalog/AgentCatalog.module.css");
static PICKER: Module = Module::new("setup/AgentCatalog/CatalogPicker.module.css");

/// A command that starts an agent over ACP, as it is saved.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConnectionDraft {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    pub mode: Option<String>,
    pub reader_mode: Option<String>,
    pub mode_option: String,
    pub model_option: String,
    pub effort_option: Option<String>,
    pub held: BTreeMap<String, String>,
    pub registry_id: Option<String>,
    pub registry_version: Option<String>,
}

/// An agent of the registry.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogAgent {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Why it can't be connected, where that isn't that it has no build for this device.
    #[serde(default)]
    pub problem: Option<String>,
    pub version: Option<String>,
    pub guide: Option<String>,
    /// Its command on this device; none where it has no build for it.
    pub command: Option<String>,
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub mode_option: Option<String>,
    pub mode: Option<String>,
    pub reader_mode: Option<String>,
}

/// How a saved command's check stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AcpCheckState {
    Unchecked,
    Checking,
    Ready,
    Failed,
}

/// A saved command, and how its check stands.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SavedAcpConnection {
    pub connection: AcpConnectionDraft,
    pub state: AcpCheckState,
    pub reason: Option<String>,
    pub version: Option<String>,
}

/// What a story's JSON gives the catalog, beside its handlers and children.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentCatalogProps {
    pub active: bool,
    pub items: Vec<CatalogAgent>,
    pub connections: Vec<SavedAcpConnection>,
    pub refreshing: bool,
    pub problem: Option<String>,
    pub error: Option<String>,
    pub saving: bool,
}

impl Default for AgentCatalogProps {
    fn default() -> AgentCatalogProps {
        AgentCatalogProps {
            active: true,
            items: Vec::new(),
            connections: Vec::new(),
            refreshing: false,
            problem: None,
            error: None,
            saving: false,
        }
    }
}

/// A command to save, new or made from a registry's agent: what `add` drafts.
fn drafted(item: Option<&CatalogAgent>, id: String) -> AcpConnectionDraft {
    AcpConnectionDraft {
        id,
        name: item.map(|item| item.name.clone()).unwrap_or_default(),
        command: item
            .and_then(|item| item.command.clone())
            .unwrap_or_default(),
        args: item.map(|item| item.args.clone()).unwrap_or_default(),
        env: Some(item.and_then(|item| item.env.clone()).unwrap_or_default()),
        mode: match item {
            None => Some("default".into()),
            Some(item) => item.mode.clone(),
        },
        reader_mode: match item {
            None => Some("default".into()),
            Some(item) => item.reader_mode.clone(),
        },
        mode_option: item
            .and_then(|item| item.mode_option.clone())
            .unwrap_or_else(|| "mode".into()),
        model_option: "model".into(),
        effort_option: None,
        held: BTreeMap::new(),
        registry_id: item.map(|item| item.id.clone()),
        registry_version: item.and_then(|item| item.version.clone()),
    }
}

/// An id for a new command, unique in this run.
fn fresh_id() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("acp-{nanos:x}-{:x}", COUNT.fetch_add(1, Ordering::Relaxed))
}

/// Whether an agent of the registry is found by what is typed: in its name or what it is, whatever the case.
fn matches(item: &CatalogAgent, query: &str) -> bool {
    format!("{} {}", item.name, item.description)
        .to_lowercase()
        .contains(&query.to_lowercase())
}

/// The form's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Name,
    Command,
    Args,
    Mode,
    ReaderMode,
    Env,
    ModeOption,
    ModelOption,
    EffortOption,
    Held,
}

const KEYS: [Key; 10] = [
    Key::Name,
    Key::Command,
    Key::Args,
    Key::Mode,
    Key::ReaderMode,
    Key::Env,
    Key::ModeOption,
    Key::ModelOption,
    Key::EffortOption,
    Key::Held,
];

impl Key {
    fn as_str(self) -> &'static str {
        match self {
            Key::Name => "name",
            Key::Command => "command",
            Key::Args => "args",
            Key::Mode => "mode",
            Key::ReaderMode => "readerMode",
            Key::Env => "env",
            Key::ModeOption => "modeOption",
            Key::ModelOption => "modelOption",
            Key::EffortOption => "effortOption",
            Key::Held => "held",
        }
    }

    /// Whether it is in the form's advanced part, which a problem at it opens.
    fn advanced(self) -> bool {
        matches!(
            self,
            Key::Env | Key::ModeOption | Key::ModelOption | Key::EffortOption | Key::Held
        )
    }
}

/// What the form's fields hold, as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Typed {
    name: String,
    command: String,
    args: String,
    mode: String,
    reader_mode: String,
    env: String,
    mode_option: String,
    model_option: String,
    effort_option: String,
    held: String,
}

impl Typed {
    /// A command as its form first shows it: its lists and maps as JSON.
    fn of(draft: &AcpConnectionDraft) -> Typed {
        Typed {
            name: draft.name.clone(),
            command: draft.command.clone(),
            args: json(&draft.args),
            mode: draft.mode.clone().unwrap_or_default(),
            reader_mode: draft.reader_mode.clone().unwrap_or_default(),
            env: json(&draft.env.clone().unwrap_or_default()),
            mode_option: draft.mode_option.clone(),
            model_option: draft.model_option.clone(),
            effort_option: draft.effort_option.clone().unwrap_or_default(),
            held: json(&draft.held),
        }
    }

    fn get(&self, key: Key) -> &str {
        match key {
            Key::Name => &self.name,
            Key::Command => &self.command,
            Key::Args => &self.args,
            Key::Mode => &self.mode,
            Key::ReaderMode => &self.reader_mode,
            Key::Env => &self.env,
            Key::ModeOption => &self.mode_option,
            Key::ModelOption => &self.model_option,
            Key::EffortOption => &self.effort_option,
            Key::Held => &self.held,
        }
    }

    fn set(&mut self, key: Key, value: String) {
        *match key {
            Key::Name => &mut self.name,
            Key::Command => &mut self.command,
            Key::Args => &mut self.args,
            Key::Mode => &mut self.mode,
            Key::ReaderMode => &mut self.reader_mode,
            Key::Env => &mut self.env,
            Key::ModeOption => &mut self.mode_option,
            Key::ModelOption => &mut self.model_option,
            Key::EffortOption => &mut self.effort_option,
            Key::Held => &mut self.held,
        } = value;
    }
}

/// A value written as JSON, as `JSON.stringify` writes it.
fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// A JSON object whose values are all strings, as a map; `None` where it is anything else.
fn strings(value: &serde_json::Value) -> Option<BTreeMap<String, String>> {
    value
        .as_object()?
        .iter()
        .map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect()
}

/// Whether a name is one an environment variable can have: `^[A-Za-z_][A-Za-z0-9_]*$`.
fn variable(name: &str) -> bool {
    let mut letters = name.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// The command the form saves, of what is typed over what it opened with; or the first field that won't do, and why.
fn saved(
    initial: &AcpConnectionDraft,
    typed: &Typed,
) -> Result<AcpConnectionDraft, (Key, &'static str)> {
    let said = &words().kit.setup.agent_catalog;
    if typed.name.trim().is_empty() {
        return Err((Key::Name, said.needs_name));
    }
    if typed.command.trim().is_empty() {
        return Err((Key::Command, said.needs_command));
    }
    let args: serde_json::Value =
        serde_json::from_str(&typed.args).map_err(|_| (Key::Args, said.args_not_json))?;
    let args: Vec<String> = args
        .as_array()
        .and_then(|args| {
            args.iter()
                .map(|arg| arg.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or((Key::Args, said.arg_not_string))?;
    let held: serde_json::Value =
        serde_json::from_str(&typed.held).map_err(|_| (Key::Held, said.held_not_json))?;
    let held = strings(&held).ok_or((Key::Held, said.held_not_string))?;
    let env: serde_json::Value =
        serde_json::from_str(&typed.env).map_err(|_| (Key::Env, said.env_not_json))?;
    let env = strings(&env)
        .filter(|env| env.keys().all(|name| variable(name)))
        .ok_or((Key::Env, said.env_invalid))?;
    // A mode left empty is none; an option's name left empty stays as typed.
    let or_none = |typed: &str| (!typed.is_empty()).then(|| typed.to_owned());
    Ok(AcpConnectionDraft {
        name: typed.name.trim().to_owned(),
        command: typed.command.trim().to_owned(),
        args,
        env: Some(env),
        mode: or_none(&typed.mode),
        reader_mode: or_none(&typed.reader_mode),
        mode_option: typed.mode_option.clone(),
        model_option: typed.model_option.clone(),
        effort_option: or_none(&typed.effort_option),
        held,
        ..initial.clone()
    })
}

/// Closes the form once its command is saved.
pub type Saved = Rc<dyn Fn(&mut App)>;

type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type OfId = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type Save = Rc<dyn Fn(&AcpConnectionDraft, Saved, &mut Window, &mut App)>;
/// Drafts a new command, of a registry's agent or of nothing.
type Add = Rc<dyn Fn(Option<&CatalogAgent>, &mut App)>;

/// What is open over the catalog.
#[derive(Clone, Default)]
struct Open {
    browse: bool,
    draft: Option<AcpConnectionDraft>,
}

/// Registry discovery and saved commands.
#[derive(IntoElement)]
pub struct AgentCatalog {
    id: ElementId,
    props: AgentCatalogProps,
    heading_level: HeadingLevel,
    ids: Rc<dyn Fn() -> String>,
    on_refresh: Option<Do>,
    on_save: Option<Save>,
    on_check: Option<OfId>,
    on_remove: Option<OfId>,
    on_guide: Option<OfId>,
    children: Vec<AnyElement>,
}

impl AgentCatalog {
    pub fn new(id: impl Into<ElementId>, props: AgentCatalogProps) -> AgentCatalog {
        AgentCatalog {
            id: id.into(),
            props,
            heading_level: HeadingLevel::H2,
            ids: Rc::new(fresh_id),
            on_refresh: None,
            on_save: None,
            on_check: None,
            on_remove: None,
            on_guide: None,
            children: Vec::new(),
        }
    }

    /// The rank of the section's name.
    pub fn heading_level(mut self, level: HeadingLevel) -> AgentCatalog {
        self.heading_level = level;
        self
    }

    /// What names a new command, in place of the kit's own ids.
    pub fn ids(mut self, ids: impl Fn() -> String + 'static) -> AgentCatalog {
        self.ids = Rc::new(ids);
        self
    }

    /// Reads the registry again; called as Browse agents opens, too.
    pub fn on_refresh(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AgentCatalog {
        self.on_refresh = Some(Rc::new(on));
        self
    }

    /// Saves a command; what it is given closes the form once it is saved.
    pub fn on_save(
        mut self,
        on: impl Fn(&AcpConnectionDraft, Saved, &mut Window, &mut App) + 'static,
    ) -> AgentCatalog {
        self.on_save = Some(Rc::new(on));
        self
    }

    /// Checks a saved command, by its id.
    pub fn on_check(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> AgentCatalog {
        self.on_check = Some(Rc::new(on));
        self
    }

    /// Removes a saved command, by its id; while it is checked, that stops its check.
    pub fn on_remove(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> AgentCatalog {
        self.on_remove = Some(Rc::new(on));
        self
    }

    /// Opens an agent's guide, by its address.
    pub fn on_guide(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> AgentCatalog {
        self.on_guide = Some(Rc::new(on));
        self
    }
}

/// First in the section, over the commands added: the agents the app runs that aren't on the computer yet, to
/// install.
impl ParentElement for AgentCatalog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// A press that hands on an id.
fn of_id(on: &Option<OfId>, id: &str) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (on, id) = (on.clone(), id.to_owned());
    move |_, window, cx| {
        if let Some(on) = &on {
            on(&id, window, cx);
        }
    }
}

/// A status a screen reader hears when it changes, without being interrupted.
fn polite(root: gpui_kit::Stateful<gpui_kit::Div>) -> AnyElement {
    root.aria(Aria {
        live: Some(Live::Polite),
        ..Aria::default()
    })
    .observe()
    .into_any_element()
}

impl RenderOnce for AgentCatalog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.agent_catalog;
        let id = self.id;
        let AgentCatalogProps {
            active,
            items,
            connections,
            refreshing,
            problem,
            error,
            saving,
        } = self.props;
        let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| Open::default());
        let Open { browse, draft } = open.read(cx).clone();
        let ids = self.ids;
        // A new command's form, of a registry's agent or of nothing; it closes the registry's agents.
        let add: Add = {
            let open = open.clone();
            Rc::new(move |item, cx| {
                let draft = drafted(item, ids());
                open.update(cx, |open, cx| {
                    open.browse = false;
                    open.draft = Some(draft);
                    cx.notify();
                });
            })
        };

        let browses = {
            let (open, on_refresh) = (open.clone(), self.on_refresh.clone());
            Button::new((id.clone(), "browse"), said.browse)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| {
                    open.update(cx, |open, cx| {
                        open.browse = true;
                        cx.notify();
                    });
                    if let Some(on_refresh) = &on_refresh {
                        on_refresh(window, cx);
                    }
                })
        };
        let adds = {
            let add = add.clone();
            Button::new((id.clone(), "add"), said.add_command)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Quiet)
                .icon(IconName::Plus)
                .on_click(move |_, _, cx| add(None, cx))
        };
        let mut group = SettingGroup::new(id.clone(), said.title)
            .heading_level(self.heading_level)
            .note(if connections.is_empty() {
                said.intro
            } else {
                said.intro_and_checks
            })
            .action(match in_settings_page() {
                // A settings page puts each of the two in its flex row (`.sectionAction`), centred and apart.
                true => El::new()
                    .style("display", "flex")
                    .style("align-items", "center")
                    .style("gap", "8px")
                    .element(browses)
                    .element(adds),
                false => El::new().inline(browses).inline(adds),
            });
        group.extend(self.children);
        if let Some(error) = &error {
            group = group.child(Problem::new(
                (id.clone(), "error"),
                SharedString::from(error.clone()),
            ));
        }
        if !connections.is_empty() {
            let mut list = SettingItems::new((id.clone(), "added")).label(said.added);
            for saved in &connections {
                let connection = &saved.connection;
                let row: ElementId = (id.clone(), SharedString::from(connection.id.clone())).into();
                let checking = saved.state == AcpCheckState::Checking;
                let check = || {
                    Button::new((row.clone(), "check"), said.check)
                        .size(ButtonSize::Small)
                        .on_click(of_id(&self.on_check, &connection.id))
                };
                let state = match saved.state {
                    AcpCheckState::Unchecked => said.state.unchecked,
                    AcpCheckState::Checking => said.state.checking,
                    AcpCheckState::Ready => said.state.ready,
                    AcpCheckState::Failed => said.state.failed,
                };
                let mut detail = El::new().tag("span").text(match &saved.version {
                    None => state.to_owned(),
                    Some(version) => format!("{state} · {version}"),
                });
                if saved.state == AcpCheckState::Failed {
                    detail = detail.class(&STYLES, "failed");
                }
                if checking {
                    detail = detail
                        // A status isn't named by its words; the kit's CSS names an inline host by them unless it
                        // has a name already.
                        .on(div()
                            .id((row.clone(), "status"))
                            .role(Role::Status)
                            .aria_label(""))
                        .finish(polite);
                }
                let mut actions = div().flex().items_center().gap(px(2.));
                if saved.state == AcpCheckState::Ready {
                    actions = actions.child(check());
                }
                if !checking {
                    let (open, connection) = (open.clone(), connection.clone());
                    actions = actions.child(
                        Button::new((row.clone(), "edit"), said.edit)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, _, cx| {
                                open.update(cx, |open, cx| {
                                    open.draft = Some(connection.clone());
                                    cx.notify();
                                });
                            }),
                    );
                }
                actions = actions.child(
                    Button::new(
                        (row.clone(), "remove"),
                        if checking {
                            said.cancel_and_remove
                        } else {
                            said.remove
                        },
                    )
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .on_click(of_id(&self.on_remove, &connection.id)),
                );
                let mut item =
                    SettingItem::new(row.clone(), SharedString::from(connection.name.clone()))
                        .icon(IconName::Terminal)
                        .detail(Said::Line(vec![Bit::Span(Box::new(detail))]))
                        .actions(actions);
                // Not yet checked, or checked and refused: its check stays in view.
                if matches!(
                    saved.state,
                    AcpCheckState::Unchecked | AcpCheckState::Failed
                ) {
                    item = item.control(check());
                }
                list = list.item(item);
            }
            group = group.child(list);
        }
        // Why a check failed, each said under the list by the command it is about.
        for saved in &connections {
            if let Some(reason) = &saved.reason {
                group = group.child(
                    Problem::new(
                        (
                            id.clone(),
                            SharedString::from(format!("reason-{}", saved.connection.id)),
                        ),
                        SharedString::from(said.reason(&saved.connection.name, reason)),
                    )
                    .size(ProblemSize::Small),
                );
            }
        }
        if browse && active {
            group = group.child(catalog_picker(
                Picker {
                    id: (id.clone(), "picker").into(),
                    items,
                    refreshing,
                    problem,
                    on_close: {
                        let open = open.clone();
                        Rc::new(move |_, cx| {
                            open.update(cx, |open, cx| {
                                open.browse = false;
                                cx.notify();
                            });
                        })
                    },
                    on_connect: add.clone(),
                    on_refresh: self.on_refresh.clone(),
                    on_guide: self.on_guide.clone(),
                },
                window,
                cx,
            ));
        }
        if let Some(draft) = draft {
            let form = connection_form(
                Form {
                    id: (id.clone(), SharedString::from(format!("form-{}", draft.id))).into(),
                    active,
                    initial: draft,
                    saving,
                    error,
                    on_close: {
                        let open = open.clone();
                        Rc::new(move |cx| {
                            open.update(cx, |open, cx| {
                                open.draft = None;
                                cx.notify();
                            });
                        })
                    },
                    on_save: self.on_save.clone(),
                },
                window,
                cx,
            );
            if let Some(form) = form {
                group = group.child(form);
            }
        }
        group
    }
}

/// The form that saves a command.
struct Form {
    id: ElementId,
    active: bool,
    initial: AcpConnectionDraft,
    saving: bool,
    error: Option<String>,
    on_close: Saved,
    on_save: Option<Save>,
}

/// What the form keeps while it is open, shown or not.
struct Filled {
    typed: Typed,
    invalid: Option<(Key, &'static str)>,
    /// Whether its advanced part is open.
    advanced: bool,
    /// Each field's call for the focus, as a problem is found at it.
    focus: Vec<Rc<Cell<bool>>>,
}

fn connection_form(form: Form, window: &mut Window, cx: &mut App) -> Option<Dialog> {
    let said = &words().kit.setup.agent_catalog;
    let Form {
        id,
        active,
        initial,
        saving,
        error,
        on_close,
        on_save,
    } = form;
    // Kept whether it shows or not: another section showing doesn't lose what was typed.
    let filled = window.use_keyed_state((id.clone(), "filled"), cx, |_, _| Filled {
        typed: Typed::of(&initial),
        invalid: None,
        advanced: false,
        focus: KEYS.iter().map(|_| Rc::new(Cell::new(false))).collect(),
    });
    if !active {
        return None;
    }
    let (invalid, advanced) = {
        let filled = filled.read(cx);
        (filled.invalid, filled.advanced)
    };
    let field_id = |key: Key| -> ElementId { (id.clone(), key.as_str()).into() };
    let field = |key: Key, label: &'static str, cx: &App| -> El {
        let area = matches!(key, Key::Args | Key::Env | Key::Held);
        let (typed, focus) = {
            let filled = filled.read(cx);
            let at = KEYS.iter().position(|one| *one == key).unwrap_or(0);
            (filled.typed.get(key).to_owned(), filled.focus[at].clone())
        };
        let wrong = invalid.filter(|(at, _)| *at == key);
        let kept = filled.clone();
        let mut input = if area {
            Field::area(field_id(key)).rows(2)
        } else {
            Field::new(field_id(key))
        }
        .default_value(typed)
        .aria_label(label)
        .invalid(wrong.is_some())
        .focus_when(focus)
        .on_change(move |value, _, cx| {
            let value = value.to_string();
            kept.update(cx, |filled, _| filled.typed.set(key, value));
        });
        if let Some((_, message)) = wrong {
            input = input.description(message);
        }
        let label = el(&STYLES, "field").tag("label").text(label);
        if area {
            label.child(el(&STYLES, "code").styling(input))
        } else {
            label.element(input)
        }
    };

    let submit: Do = {
        let (filled, initial, on_save, on_close) =
            (filled.clone(), initial.clone(), on_save, on_close.clone());
        Rc::new(move |window, cx| {
            let typed = filled.read(cx).typed.clone();
            match saved(&initial, &typed) {
                Ok(draft) => {
                    filled.update(cx, |filled, cx| {
                        filled.invalid = None;
                        cx.notify();
                    });
                    if let Some(on_save) = &on_save {
                        // Closed since, or written in, it isn't this save's to close: another may be open, and what
                        // was written is to be saved too.
                        let (form, close) = (filled.downgrade(), on_close.clone());
                        let closes: Saved = Rc::new(move |cx| {
                            let as_saved = form
                                .upgrade()
                                .is_some_and(|filled| filled.read(cx).typed == typed);
                            if as_saved {
                                close(cx);
                            }
                        });
                        on_save(&draft, closes, window, cx);
                    }
                }
                Err((key, message)) => filled.update(cx, |filled, cx| {
                    filled.invalid = Some((key, message));
                    filled.advanced |= key.advanced();
                    if let Some(at) = KEYS.iter().position(|one| *one == key) {
                        filled.focus[at].set(true);
                    }
                    cx.notify();
                }),
            }
        })
    };

    let (close, close_too) = (on_close.clone(), on_close);
    let submits = submit.clone();
    let mut dialog = Dialog::new(
        (id.clone(), "dialog"),
        if initial.name.is_empty() {
            SharedString::from(said.add_title)
        } else {
            SharedString::from(said.connect_title(&initial.name))
        },
        move |_, cx| close(cx),
    )
    .description(said.form_note)
    .width(560.)
    .tall(true)
    .on_submit(move |window, cx| submits(window, cx))
    .actions([
        Button::new((id.clone(), "close"), said.close)
            .variant(ButtonVariant::Quiet)
            .on_click(move |_, _, cx| close_too(cx))
            .into_any_element(),
        Button::new((id.clone(), "save"), said.save)
            .submit(true)
            .busy(saving)
            .into_any_element(),
    ])
    .child(field(Key::Name, said.name, cx))
    .child(field(Key::Command, said.executable, cx))
    .child(field(Key::Args, said.arguments, cx))
    .child(
        el(&STYLES, "pair")
            .child(field(Key::Mode, said.mode, cx))
            .child(field(Key::ReaderMode, said.reader_mode, cx)),
    )
    .child(el(&STYLES, "note").tag("p").text(said.mode_note));

    // `<details>`: a line that opens what is under it.
    let summary_id: ElementId = (id.clone(), "advanced").into();
    let (root, pointer) = Pressable {
        expanded: Some(advanced),
        on_click: Some({
            let filled = filled.clone();
            Rc::new(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                filled.update(cx, |filled, cx| {
                    filled.advanced = !filled.advanced;
                    cx.notify();
                });
            })
        }),
        ..Pressable::new(
            summary_id.clone(),
            said.session_options.into(),
            forced::take(Kind::new("summary")),
        )
    }
    .build(window, cx);
    let mut details = El::new().tag("details").child(
        El::new()
            .tag("summary")
            .style("display", "flex")
            .style("align-items", "center")
            .style("gap", "6px")
            .style("cursor", "pointer")
            .id(summary_id)
            .pointer(pointer)
            .on(root)
            .observed()
            // Its marker takes the same room open or closed, as the browser's does.
            .child(
                caret(advanced).style("margin-right", if advanced { "-0.23px" } else { "1.77px" }),
            )
            .text(said.session_options),
    );
    if advanced {
        details = details.child(
            el(&STYLES, "options")
                .child(field(Key::Env, said.environment, cx))
                .child(field(Key::ModeOption, said.mode_option, cx))
                .child(field(Key::ModelOption, said.model_option, cx))
                .child(field(Key::EffortOption, said.effort_option, cx))
                .child(field(Key::Held, said.held, cx)),
        );
    }
    dialog = dialog.child(details);
    if let Some((_, message)) = invalid {
        dialog = dialog.child(FieldError::new((id.clone(), "invalid"), message));
    }
    if let Some(error) = error {
        dialog = dialog.child(Problem::new((id, "error"), SharedString::from(error)));
    }
    Some(dialog)
}

/// Browse agents: the ACP registry's agents to connect, found by a field over them. Each is a module, flat on the
/// dialog's paper: its initial on a round, its name and version, what it is in a line or two, and, where it can't run
/// here, why. The whole module connects it, its maker's guide on hover beside the way in. The list keeps its height
/// as it is filtered, read or found empty, so the dialog never jumps. Its own command and reading the registry again
/// are the dialog's quiet ways at its foot. Arrow keys go from the field down the agents and back.
struct Picker {
    id: ElementId,
    items: Vec<CatalogAgent>,
    refreshing: bool,
    problem: Option<String>,
    on_close: Do,
    on_connect: Add,
    on_refresh: Option<Do>,
    on_guide: Option<OfId>,
}

/// The field's subscription, kept while the picker is open.
#[derive(Default)]
struct Listening(Option<gpui_kit::Subscription>);

fn catalog_picker(picker: Picker, window: &mut Window, cx: &mut App) -> El {
    let t = &words().kit.setup.catalog_picker;
    let Picker {
        id,
        items,
        refreshing,
        problem,
        on_close,
        on_connect,
        on_refresh,
        on_guide,
    } = picker;
    let find: Entity<InputState> =
        window.use_keyed_state((id.clone(), "find"), cx, |window, cx| {
            InputState::new(window, cx).placeholder(t.find)
        });
    let theme = cx.theme().tokens;
    find.update(cx, |input, _| {
        input.set_editor_style(InputEditorStyle {
            foreground: colour(theme.t_1),
            muted_foreground: colour(theme.t_3),
            caret: colour(theme.t_1),
            selection: colour(theme.selection),
            ..InputEditorStyle::default()
        });
    });
    let listening =
        window.use_keyed_state((id.clone(), "listening"), cx, |_, _| Listening::default());
    if listening.read(cx).0.is_none() {
        let subscription = window.subscribe(&find, cx, |_, event, window, _| {
            if matches!(event, InputEvent::Change) {
                window.refresh();
            }
        });
        listening.update(cx, |listening, _| listening.0 = Some(subscription));
    }
    let query: SharedString = find.read(cx).value();
    let typed = query.trim().to_owned();
    let field_focus: FocusHandle = find.read(cx).focus_handle(cx);
    let shown: Vec<&CatalogAgent> = items.iter().filter(|item| matches(item, &typed)).collect();

    // From the field down the agents that can be connected, and back up to it; a letter typed on one goes to the
    // field.
    let heads: Rc<Vec<FocusHandle>> = Rc::new(
        shown
            .iter()
            .filter(|item| item.command.is_some())
            .map(|item| {
                focus_handle(
                    &(id.clone(), SharedString::from(format!("head-{}", item.id))).into(),
                    window,
                    cx,
                )
            })
            .collect(),
    );

    // What stands in the list's place: the agents' shapes while the registry is first read, else why there are none.
    let empty: Option<El> = if !shown.is_empty() {
        None
    } else if items.is_empty() && refreshing {
        let mut list = el(&PICKER, "list").tag("ul").attr("aria-hidden", "true");
        for (at, width) in [0.42_f32, 0.3, 0.36, 0.26].into_iter().enumerate() {
            let share = |width: f32| Width::Share((width * 100.).round() / 100.);
            let row: ElementId =
                (id.clone(), SharedString::from(format!("placeholder-{at}"))).into();
            list =
                list.child(
                    el(&PICKER, "placeholder")
                        .tag("li")
                        .child(el(&PICKER, "placeholderMark").styling(
                            Skeleton::new((row.clone(), "mark")).shape(SkeletonShape::Block),
                        ))
                        .child(
                            el(&PICKER, "placeholderWords")
                                .tag("span")
                                .element(Skeleton::new((row.clone(), "name")).width(share(width)))
                                .element(Skeleton::new((row, "about")).width(share(width + 0.4))),
                        ),
                );
        }
        Some(list)
    } else if items.is_empty() && problem.is_some() {
        None
    } else {
        let none = items.is_empty();
        Some(
            el(&PICKER, "empty")
                .child(
                    el(&PICKER, "emptyMark")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .glyph(
                            Icon::new(if none {
                                IconName::Agents
                            } else {
                                IconName::Search
                            })
                            .size(16.),
                        ),
                )
                .child(el(&PICKER, "emptyTitle").tag("p").text(if none {
                    t.empty.to_owned()
                } else {
                    t.no_match(&typed)
                }))
                .child(el(&PICKER, "emptyLine").tag("p").text(if none {
                    t.empty_line
                } else {
                    t.no_match_line
                })),
        )
    };

    // The field: the search mark, and the input as the module's `.find input`.
    let focused = field_focus.contains_focused(window, cx);
    let (walk, label_focus) = (heads.clone(), field_focus.clone());
    let field_host = div()
        .id((id.clone(), "searchbox"))
        .role(Role::SearchInput)
        .aria_label(t.find)
        .when(!query.is_empty(), |field| field.aria_value(query.clone()))
        .aria_placeholder(t.find)
        .flex()
        .items_center()
        .flex_1()
        .min_w(px(0.))
        .track_focus(&field_focus)
        .capture_key_down(move |event, window, cx| {
            if event.keystroke.key == "down"
                && let Some(head) = walk.first()
            {
                window.focus(head, cx);
                cx.stop_propagation();
            }
        });
    let search = el(&PICKER, "find")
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
            El::new()
                .tag("input")
                .attr("type", "search")
                .on(field_host)
                .observed()
                .element(LineInput::new(&find).spell_check(false)),
        );

    let mut results = el(&PICKER, "results").id((id.clone(), "results")).child({
        // Inline in the web, holding only what is out of flow: no line of its own.
        let output = El::new()
            .tag("output")
            .style("position", "absolute")
            .on(div().id((id.clone(), "refreshing")).role(Role::Status))
            .finish(polite);
        if refreshing {
            output.element(VisuallyHidden::new(t.refreshing))
        } else {
            output
        }
    });
    if !shown.is_empty() {
        let mut list = el(&PICKER, "list")
            .tag("ul")
            .on(div()
                .id((id.clone(), "list"))
                .role(Role::List)
                .aria_label(t.label))
            .observed();
        let mut at_head = 0_usize;
        for item in &shown {
            let unavailable = item.command.is_none();
            let row: ElementId =
                (id.clone(), SharedString::from(format!("agent-{}", item.id))).into();
            let head_id: ElementId =
                (id.clone(), SharedString::from(format!("head-{}", item.id))).into();
            let why = unavailable.then(|| {
                item.problem
                    .clone()
                    .unwrap_or_else(|| t.no_build.to_owned())
            });
            let about = match &why {
                Some(why) => format!("{} {why}", item.description),
                None => item.description.clone(),
            };
            let at = at_head;
            if !unavailable {
                at_head += 1;
            }
            let (root, pointer) = Pressable {
                disabled: unavailable,
                description: Some(about.into()),
                focus: (!unavailable).then(|| heads[at].clone()),
                on_click: Some({
                    let (on_connect, item) = (on_connect.clone(), (*item).clone());
                    Rc::new(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        on_connect(Some(&item), cx)
                    })
                }),
                ..Pressable::new(
                    head_id.clone(),
                    t.connect(&item.name).into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            let (walk, field) = (heads.clone(), field_focus.clone());
            let root = root.on_key_down(move |event, window, cx| {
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
            let initial: String = item
                .name
                .trim()
                .chars()
                .next()
                .map(|first| first.to_uppercase().collect())
                .unwrap_or_default();
            let mut name = el(&PICKER, "name").tag("span").text(item.name.clone());
            if let Some(version) = &item.version {
                name = name.child(el(&PICKER, "version").tag("span").text(version.clone()));
            }
            let mut said_about = el(&PICKER, "about").tag("span").child(
                el(&PICKER, "description")
                    .tag("span")
                    .text(item.description.clone()),
            );
            if let Some(why) = why {
                said_about = said_about.child(el(&PICKER, "why").tag("span").text(why));
            }
            let head = el(&PICKER, "head")
                .tag("button")
                .attr("data-head", "true")
                .disabled(unavailable)
                .id(head_id)
                .pointer(pointer)
                .on(root)
                // `Pressable` doesn't write that it is disabled on its node, as the web's button says it.
                .finish(move |host| {
                    host.aria(Aria {
                        disabled: unavailable,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
                .child(
                    el(&PICKER, "mark")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text(initial),
                )
                .child(
                    el(&PICKER, "words")
                        .tag("span")
                        .child(name)
                        .child(said_about),
                );
            let mut end = el(&PICKER, "end").tag("span");
            if let Some(guide) = &item.guide {
                end = end.element(
                    Button::new((row.clone(), "guide"), t.guide)
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .trailing_icon(IconName::External)
                        .class(&PICKER, "guide")
                        .on_click(of_id(&on_guide, guide)),
                );
            }
            if !unavailable {
                end = end.child(
                    el(&PICKER, "chevron")
                        .tag("svg")
                        .styling(Icon::new(IconName::Chevron).size(12.)),
                );
            }
            let mut agent = el(&PICKER, "agent")
                .tag("li")
                .on(div().id(row).role(Role::ListItem))
                .observed();
            if unavailable {
                agent = agent.attr("data-unavailable", "true");
            }
            list = list.child(agent.child(head).child(end));
        }
        results = results.child(list);
    }
    if let Some(empty) = empty {
        results = results.child(empty);
    }

    let refresh = {
        let on_refresh = on_refresh.clone();
        Button::new((id.clone(), "refresh"), t.refresh)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .icon(IconName::Reload)
            .busy(refreshing)
            .on_click(move |_, window, cx| {
                if let Some(on_refresh) = &on_refresh {
                    on_refresh(window, cx);
                }
            })
    };
    let custom = Button::new((id.clone(), "custom"), t.custom)
        .variant(ButtonVariant::Quiet)
        .size(ButtonSize::Small)
        .icon(IconName::Terminal)
        .on_click(move |_, _, cx| on_connect(None, cx));
    let escape = find.clone();
    let mut dialog = Dialog::new((id.clone(), "dialog"), t.title, move |window, cx| {
        on_close(window, cx)
    })
    .width(580.)
    .tall(true)
    // Escape empties the search first; again, it closes the dialog.
    .on_escape_key_down(move |key, window, cx| {
        if !escape.read(cx).value().is_empty() {
            key.prevent_default();
            escape.update(cx, |input, cx| input.set_value("", window, cx));
            window.refresh();
        }
    })
    .actions([el(&PICKER, "foot")
        .element(refresh)
        .element(custom)
        .into_any_element()])
    .child(search);
    if let Some(problem) = problem {
        dialog = dialog.child(el(&PICKER, "problem").styling(
            Problem::new((id, "problem"), SharedString::from(problem)).size(ProblemSize::Small),
        ));
    }
    el(&PICKER, "dialog")
        .holding()
        .styling(dialog.child(results))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The web's section heading holds its two buttons in a flex row: level, and apart.
    #[test]
    fn sets_the_headings_buttons_level_and_apart_on_a_settings_page() {
        use crate::{
            harness::{app, named, open},
            setting_parts::InSettingsPage,
        };
        use gpui_kit::{Role, div, prelude::*, px};

        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let props: AgentCatalogProps = serde_json::from_value(serde_json::json!({
                "active": true, "items": [], "connections": [], "busy": [],
            }))
            .expect("props");
            div()
                .w(px(600.))
                .child(InSettingsPage::provide(AgentCatalog::new(
                    "more",
                    props.clone(),
                )))
                .into_any_element()
        });
        let said = &words().kit.setup.agent_catalog;
        let browse = named(cx, Role::Button, said.browse).expect("browse");
        let add = named(cx, Role::Button, said.add_command).expect("add");
        assert_eq!(browse.bounds.center().y, add.bounds.center().y);
        assert_eq!(add.bounds.left() - browse.bounds.right(), px(8.));
    }

    /// As a save goes through, it closes its own form as it was saved, never one opened or written in since.
    #[test]
    fn a_save_closes_the_form_it_saved_alone() {
        use std::cell::RefCell;

        use crate::harness::{app, click, frame, named, of_role, open, press};
        use gpui_kit::{Role, VisualTestContext, prelude::*};

        let saves: Rc<RefCell<Vec<Saved>>> = Rc::default();
        let held = saves.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let held = held.clone();
            let props = AgentCatalogProps {
                active: true,
                ..AgentCatalogProps::default()
            };
            AgentCatalog::new("more", props)
                .on_save(move |_, saved, _, _| held.borrow_mut().push(saved))
                .into_any_element()
        });
        let said = &words().kit.setup.agent_catalog;
        let write = |label: &str, words: &str, cx: &mut VisualTestContext| {
            let field = named(cx, Role::TextInput, label).expect(label);
            click(field.bounds.center(), cx);
            cx.simulate_input(words);
            frame(cx);
        };
        let name = |cx: &mut VisualTestContext| {
            named(cx, Role::TextInput, said.name)
                .and_then(|field| field.node.value().map(str::to_owned))
        };
        let through = |cx: &mut VisualTestContext| {
            let saved = saves.borrow_mut().remove(0);
            cx.update(|_, cx| saved(cx));
            frame(cx);
            frame(cx);
        };
        press(said.add_command, cx);
        frame(cx);
        write(said.name, "First", cx);
        write(said.executable, "agent", cx);
        press(said.save, cx);
        assert_eq!(saves.borrow().len(), 1);
        press(said.close, cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        frame(cx);
        frame(cx);
        assert!(of_role(cx, Role::Dialog).is_empty());
        press(said.add_command, cx);
        frame(cx);
        write(said.name, "Second", cx);
        write(said.executable, "agent", cx);
        through(cx);
        assert_eq!(name(cx).as_deref(), Some("Second"));
        press(said.save, cx);
        write(said.name, "2", cx);
        let written = name(cx);
        through(cx);
        assert_eq!(name(cx), written);
        press(said.save, cx);
        through(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        frame(cx);
        frame(cx);
        assert_eq!(name(cx), None);
    }

    fn goose() -> CatalogAgent {
        CatalogAgent {
            id: "goose".into(),
            name: "Goose".into(),
            description: "An engineering agent".into(),
            problem: None,
            version: Some("1.2.3".into()),
            guide: Some("https://example.test/setup".into()),
            command: Some("goose".into()),
            args: vec!["acp".into()],
            env: None,
            mode_option: None,
            mode: Some("approve".into()),
            reader_mode: Some("approve".into()),
        }
    }

    fn typed_over(draft: &AcpConnectionDraft, change: impl FnOnce(&mut Typed)) -> Typed {
        let mut typed = Typed::of(draft);
        change(&mut typed);
        typed
    }

    /// "browses metadata and filters it": by name or by what it is, whatever the case.
    #[test]
    fn finds_an_agent_by_its_name_or_what_it_is() {
        assert!(matches(&goose(), ""));
        assert!(matches(&goose(), "GOO"));
        assert!(matches(&goose(), "engineering"));
        assert!(!matches(&goose(), "not-there"));
    }

    /// "preserves registry provenance and literal arguments when saving a connection".
    #[test]
    fn keeps_where_a_registry_agent_came_from_and_its_arguments_as_written() {
        let draft = drafted(Some(&goose()), "acp-1".into());
        let typed = typed_over(&draft, |typed| {
            typed.args = r#"["acp","a space","$(nothing)"]"#.into()
        });
        let saved = saved(&draft, &typed).expect("it saves");
        assert_eq!(saved.registry_id.as_deref(), Some("goose"));
        assert_eq!(saved.registry_version.as_deref(), Some("1.2.3"));
        assert_eq!(saved.args, ["acp", "a space", "$(nothing)"]);
        assert_eq!(saved.mode.as_deref(), Some("approve"));
    }

    /// A command of the person's own starts in the default mode, named by nothing.
    #[test]
    fn drafts_a_command_of_ones_own() {
        let draft = drafted(None, "acp-1".into());
        assert_eq!(draft.name, "");
        assert_eq!(draft.mode.as_deref(), Some("default"));
        assert_eq!(draft.reader_mode.as_deref(), Some("default"));
        assert_eq!(draft.mode_option, "mode");
        assert_eq!(draft.registry_id, None);
        let typed = Typed::of(&draft);
        assert_eq!(
            (typed.args.as_str(), typed.held.as_str(), typed.env.as_str()),
            ("[]", "{}", "{}")
        );
    }

    /// "puts a validation error at the argument field".
    #[test]
    fn says_arguments_that_arent_json_at_their_field() {
        let draft = drafted(None, "acp-1".into());
        let typed = typed_over(&draft, |typed| {
            typed.name = "My agent".into();
            typed.command = "/path/to/agent".into();
            typed.args = "not json".into();
        });
        let (key, message) = saved(&draft, &typed).expect_err("it doesn't save");
        assert_eq!(key, Key::Args);
        assert!(message.contains("Use a JSON array"));
    }

    /// "checks a saved connection … and edits it in place after a failure": the command trimmed, a mode emptied none.
    #[test]
    fn edits_a_saved_command_in_place() {
        let connection = AcpConnectionDraft {
            id: "acp-goose".into(),
            name: "Goose".into(),
            command: "goose".into(),
            args: vec!["acp".into()],
            env: None,
            mode: Some("approve".into()),
            reader_mode: Some("read".into()),
            mode_option: "mode".into(),
            model_option: "model".into(),
            effort_option: Some("effort".into()),
            held: BTreeMap::new(),
            registry_id: Some("goose".into()),
            registry_version: Some("1.2.3".into()),
        };
        let typed = typed_over(&connection, |typed| {
            typed.command = " /opt/goose ".into();
            typed.reader_mode = String::new();
        });
        assert_eq!(
            saved(&connection, &typed),
            Ok(AcpConnectionDraft {
                command: "/opt/goose".into(),
                reader_mode: None,
                env: Some(BTreeMap::new()),
                ..connection
            })
        );
    }

    /// "opens the advanced section at invalid option and environment fields and saves only valid literal values".
    #[test]
    fn says_each_field_that_wont_do_in_turn_and_saves_only_what_is_valid() {
        let said = &words().kit.setup.agent_catalog;
        let draft = drafted(None, "acp-1".into());
        let mut typed = Typed::of(&draft);
        assert_eq!(saved(&draft, &typed), Err((Key::Name, said.needs_name)));
        typed.name = " My agent ".into();
        assert_eq!(
            saved(&draft, &typed),
            Err((Key::Command, said.needs_command))
        );
        typed.command = "agent".into();
        typed.args = r#"["acp", 1]"#.into();
        assert_eq!(saved(&draft, &typed), Err((Key::Args, said.arg_not_string)));
        assert_eq!(
            said.arg_not_string,
            "Each argument must be a string in a JSON array."
        );
        typed.args = r#"["acp"]"#.into();
        typed.held = "{".into();
        assert_eq!(saved(&draft, &typed), Err((Key::Held, said.held_not_json)));
        assert!(Key::Held.advanced());
        typed.held = r#"{"model": 1}"#.into();
        assert_eq!(
            saved(&draft, &typed),
            Err((Key::Held, said.held_not_string))
        );
        assert_eq!(
            said.held_not_string,
            "Each held option needs a string value."
        );
        typed.held = r#"{"model": "large"}"#.into();
        typed.env = "{".into();
        assert_eq!(saved(&draft, &typed), Err((Key::Env, said.env_not_json)));
        assert_eq!(
            said.env_not_json,
            "Use a JSON object of environment variables and values."
        );
        typed.env = r#"{"bad-name": "yes"}"#.into();
        assert_eq!(saved(&draft, &typed), Err((Key::Env, said.env_invalid)));
        assert_eq!(
            said.env_invalid,
            "Each environment variable needs a valid name and a string value."
        );
        typed.env = r#"{"AGENT_DEBUG": "0"}"#.into();
        let saved = saved(&draft, &typed).expect("it saves");
        assert_eq!(saved.name, "My agent");
        assert_eq!(saved.args, ["acp"]);
        assert_eq!(saved.held.get("model").map(String::as_str), Some("large"));
        assert_eq!(
            saved
                .env
                .as_ref()
                .and_then(|env| env.get("AGENT_DEBUG"))
                .map(String::as_str),
            Some("0")
        );
    }

    /// An environment variable's name starts with a letter or `_`, and goes on in letters, digits and `_`.
    #[test]
    fn knows_a_name_an_environment_variable_can_have() {
        assert!(variable("AGENT_DEBUG"));
        assert!(variable("_x1"));
        assert!(!variable("bad-name"));
        assert!(!variable("1x"));
        assert!(!variable(""));
    }
}

#[cfg(test)]
mod drawn {
    use std::cell::RefCell;

    use gpui_kit::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::harness::{Count, app, click, frame, keys, nodes, open, painted};

    fn goose() -> CatalogAgent {
        CatalogAgent {
            id: "goose".into(),
            name: "Goose".into(),
            description: "An engineering agent".into(),
            problem: None,
            version: Some("1.2.3".into()),
            guide: Some("https://example.test/setup".into()),
            command: Some("goose".into()),
            args: vec!["acp".into()],
            env: None,
            mode_option: None,
            mode: Some("approve".into()),
            reader_mode: Some("approve".into()),
        }
    }

    #[derive(Clone, Default)]
    struct Heard {
        refreshed: Count,
        checked: Rc<RefCell<Vec<String>>>,
        removed: Rc<RefCell<Vec<String>>>,
        saved: Rc<RefCell<Vec<AcpConnectionDraft>>>,
    }

    fn drawn<'a>(
        props: AgentCatalogProps,
        heard: &Heard,
        app: &'a mut TestAppContext,
    ) -> &'a mut VisualTestContext {
        let heard = heard.clone();
        open(app, move |_, _| {
            let (refreshed, checked, removed, saved) = (
                heard.refreshed.clone(),
                heard.checked.clone(),
                heard.removed.clone(),
                heard.saved.clone(),
            );
            div()
                .w(px(720.))
                .child(
                    AgentCatalog::new("catalog", props.clone())
                        .ids(|| "acp-new".into())
                        .on_refresh(move |_, _| refreshed.bump())
                        .on_check(move |id, _, _| checked.borrow_mut().push(id.to_owned()))
                        .on_remove(move |id, _, _| removed.borrow_mut().push(id.to_owned()))
                        .on_save(move |draft, _, _, _| saved.borrow_mut().push(draft.clone())),
                )
                .into_any_element()
        })
    }

    fn named(
        cx: &mut VisualTestContext,
        role: Role,
        name: &str,
    ) -> Option<althar_kit::observe::Node> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
    }

    fn press(cx: &mut VisualTestContext, name: &str) {
        let button = named(cx, Role::Button, name).unwrap_or_else(|| panic!("no button {name}"));
        click(button.bounds.center(), cx);
    }

    /// "browses metadata … without saving or checking a connection".
    #[test]
    fn browses_the_registry_without_saving_or_checking() {
        let heard = Heard::default();
        let mut app = app();
        let cx = drawn(
            AgentCatalogProps {
                items: vec![goose()],
                ..AgentCatalogProps::default()
            },
            &heard,
            &mut app,
        );
        press(cx, "Browse agents");
        assert_eq!(heard.refreshed.get(), 1);
        assert!(named(cx, Role::Dialog, "Connect an agent").is_some());
        assert!(named(cx, Role::Button, "Connect Goose").is_some());
        assert!(heard.saved.borrow().is_empty());
        assert!(heard.checked.borrow().is_empty());
    }

    /// "preserves registry provenance … when saving a connection": from the registry's agent to its form, and saved.
    #[test]
    fn connects_a_registry_agent_through_its_form() {
        let heard = Heard::default();
        let mut app = app();
        let cx = drawn(
            AgentCatalogProps {
                items: vec![goose()],
                ..AgentCatalogProps::default()
            },
            &heard,
            &mut app,
        );
        press(cx, "Browse agents");
        press(cx, "Connect Goose");
        assert!(named(cx, Role::Dialog, "Connect an agent").is_none());
        press(cx, "Save connection");
        let saved = heard.saved.borrow();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, "acp-new");
        assert_eq!(saved[0].registry_id.as_deref(), Some("goose"));
        assert_eq!(saved[0].registry_version.as_deref(), Some("1.2.3"));
        assert_eq!(saved[0].args, ["acp"]);
    }

    /// A command of one's own with no name isn't saved, and says why.
    #[test]
    fn says_what_a_new_command_still_needs() {
        let heard = Heard::default();
        let mut app = app();
        let cx = drawn(AgentCatalogProps::default(), &heard, &mut app);
        press(cx, "Add command");
        assert!(named(cx, Role::Dialog, "Add an agent command").is_some());
        press(cx, "Save connection");
        assert!(heard.saved.borrow().is_empty());
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::Alert));
        press(cx, "Close");
        assert!(named(cx, Role::Dialog, "Add an agent command").is_none());
    }

    /// "checks a saved connection, offers cancellation while it checks".
    #[test]
    fn checks_a_saved_command_and_cancels_one_being_checked() {
        let connection = drafted(Some(&goose()), "acp-goose".into());
        let saved = |state| SavedAcpConnection {
            connection: connection.clone(),
            state,
            reason: None,
            version: None,
        };
        let heard = Heard::default();
        let mut app = app();
        let cx = drawn(
            AgentCatalogProps {
                connections: vec![saved(AcpCheckState::Unchecked)],
                ..AgentCatalogProps::default()
            },
            &heard,
            &mut app,
        );
        press(cx, "Check compatibility");
        assert_eq!(*heard.checked.borrow(), ["acp-goose"]);
        let mut app = crate::harness::app();
        let cx = drawn(
            AgentCatalogProps {
                connections: vec![saved(AcpCheckState::Checking)],
                ..AgentCatalogProps::default()
            },
            &heard,
            &mut app,
        );
        assert!(
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::Status)
        );
        assert!(named(cx, Role::Button, "Edit").is_none());
        press(cx, "Cancel and remove");
        assert_eq!(*heard.removed.borrow(), ["acp-goose"]);
    }

    /// The catalog as a test changes it between draws, as the web's `rerender` does.
    #[derive(Clone)]
    struct Live {
        props: Rc<RefCell<AgentCatalogProps>>,
        heard: Heard,
        guided: Rc<RefCell<Vec<String>>>,
        done: Rc<RefCell<Option<Saved>>>,
    }

    impl Live {
        fn of(props: AgentCatalogProps) -> Live {
            Live {
                props: Rc::new(RefCell::new(props)),
                heard: Heard::default(),
                guided: Rc::default(),
                done: Rc::default(),
            }
        }

        fn open<'a>(&self, app: &'a mut TestAppContext) -> &'a mut VisualTestContext {
            let live = self.clone();
            let cx = open(app, move |_, _| {
                let heard = live.heard.clone();
                let (refreshed, checked, removed, saved) =
                    (heard.refreshed, heard.checked, heard.removed, heard.saved);
                let (guided, done) = (live.guided.clone(), live.done.clone());
                div()
                    .w(px(720.))
                    .child(
                        AgentCatalog::new("catalog", live.props.borrow().clone())
                            .ids(|| "acp-new".into())
                            .on_refresh(move |_, _| refreshed.bump())
                            .on_check(move |id, _, _| checked.borrow_mut().push(id.to_owned()))
                            .on_remove(move |id, _, _| removed.borrow_mut().push(id.to_owned()))
                            .on_guide(move |link, _, _| guided.borrow_mut().push(link.to_owned()))
                            .on_save(move |draft, then, _, _| {
                                saved.borrow_mut().push(draft.clone());
                                *done.borrow_mut() = Some(then);
                            }),
                    )
                    .into_any_element()
            });
            cx.simulate_resize(gpui_kit::size(px(900.), px(1600.)));
            frame(cx);
            cx
        }

        fn change(&self, change: impl FnOnce(&mut AgentCatalogProps), cx: &mut VisualTestContext) {
            change(&mut self.props.borrow_mut());
            cx.update(|window, _| window.refresh());
            settle(cx);
        }
    }

    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            frame(cx);
        }
    }

    /// Inline in the web, the registry's live region takes no line above the list while it reads.
    #[test]
    fn reading_the_registry_leaves_the_list_where_it_stands() {
        use crate::harness::{app, named, open};
        use gpui_kit::{Role, prelude::*};
        let top = |refreshing: bool| {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let props: AgentCatalogProps = serde_json::from_value(serde_json::json!({
                    "active": true, "connections": [], "refreshing": refreshing,
                    "items": [{"id": "a", "name": "Cursor", "description": "Use it.", "command": "c", "args": []}],
                }))
                .expect("props");
                AgentCatalog::new("more", props).into_any_element()
            });
            tap(cx, words().kit.setup.agent_catalog.browse);
            cx.run_until_parked();
            let label = words().kit.setup.catalog_picker.label;
            named(cx, Role::List, label).expect("list").bounds.top()
        };
        assert_eq!(top(true), top(false));
    }

    fn tap(cx: &mut VisualTestContext, name: &str) {
        press(cx, name);
        settle(cx);
    }

    fn reads(cx: &mut VisualTestContext, words: &str) {
        let said: String = painted(cx).split_whitespace().collect();
        let words_: String = words.split_whitespace().collect();
        assert!(said.contains(&words_), "no {words:?} in {said:?}");
    }

    fn unread(cx: &mut VisualTestContext, words: &str) {
        let said: String = painted(cx).split_whitespace().collect();
        let words_: String = words.split_whitespace().collect();
        assert!(!said.contains(&words_), "{words:?} in {said:?}");
    }

    fn field(cx: &mut VisualTestContext, name: &str) -> althar_kit::observe::Node {
        nodes(cx)
            .into_iter()
            .find(|node| {
                matches!(
                    node.node.role(),
                    Role::TextInput | Role::MultilineTextInput | Role::SearchInput
                ) && node.node.label() == Some(name)
            })
            .unwrap_or_else(|| panic!("no field named {name:?}"))
    }

    /// What is typed in the field, over what it held.
    fn fill(cx: &mut VisualTestContext, name: &str, value: &str) {
        let at = field(cx, name).bounds.center();
        click(at, cx);
        keys("ctrl-a backspace", cx);
        cx.simulate_input(value);
        settle(cx);
    }

    fn value(cx: &mut VisualTestContext, name: &str) -> String {
        field(cx, name).node.value().unwrap_or_default().to_owned()
    }

    fn of(items: Vec<CatalogAgent>) -> AgentCatalogProps {
        AgentCatalogProps {
            items,
            ..AgentCatalogProps::default()
        }
    }

    fn agent(id: &str, name: &str, command: Option<&str>) -> CatalogAgent {
        CatalogAgent {
            id: id.into(),
            name: name.into(),
            command: command.map(Into::into),
            ..goose()
        }
    }

    #[test]
    fn filters_the_registry_without_saving_or_checking() {
        let live = Live::of(of(vec![goose()]));
        let mut app = app();
        let cx = live.open(&mut app);
        tap(cx, "Browse agents");
        assert_eq!(live.heard.refreshed.get(), 1);
        reads(cx, "Goose");
        fill(cx, "Search agents", "not-there");
        reads(cx, "No agents match");
        assert!(live.heard.saved.borrow().is_empty());
        assert!(live.heard.checked.borrow().is_empty());
    }

    #[test]
    fn says_the_registry_is_empty_and_holds_the_lists_place_while_first_read() {
        let live = Live::of(of(Vec::new()));
        let mut app = app();
        let cx = live.open(&mut app);
        tap(cx, "Browse agents");
        reads(cx, "No agents in the registry yet");
        unread(cx, "No agents match");
        live.change(|props| props.refreshing = true, cx);
        unread(cx, "No agents in the registry yet");
        assert!(
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::Status)
        );
        reads(cx, "Browse agents");
        live.change(
            |props| {
                props.refreshing = false;
                props.problem = Some("The registry could not be reached.".into());
            },
            cx,
        );
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::Alert));
        reads(cx, "could not be reached");
        unread(cx, "No agents in the registry yet");
    }

    #[test]
    fn goes_from_the_search_down_the_agents_and_back_and_empties_the_search_before_it_closes() {
        let listed = || {
            of(vec![
                goose(),
                agent("kiro", "Kiro", None),
                agent("pi", "Pi", Some("goose")),
            ])
        };
        let at_search = |cx: &mut VisualTestContext| {
            tap(cx, "Browse agents");
            let search = field(cx, "Search agents").bounds.center();
            click(search, cx);
        };
        // Down goes to each agent that can be connected, passing the one that can't: Enter there connects it.
        for (arrows, form) in [("down", "Connect Goose"), ("down down", "Connect Pi")] {
            let mut app = app();
            let cx = Live::of(listed()).open(&mut app);
            at_search(cx);
            keys(arrows, cx);
            keys("enter", cx);
            settle(cx);
            assert!(named(cx, Role::Dialog, form).is_some(), "{arrows}");
        }
        let mut app = app();
        let cx = Live::of(listed()).open(&mut app);
        at_search(cx);
        keys("down down up up", cx);
        // Back in the search: what is typed goes in it.
        cx.simulate_input("pi");
        settle(cx);
        assert_eq!(value(cx, "Search agents"), "pi");
        keys("escape", cx);
        settle(cx);
        assert_eq!(value(cx, "Search agents"), "");
        assert!(named(cx, Role::Dialog, "Connect an agent").is_some());
    }

    #[test]
    fn keeps_the_draft_and_puts_a_validation_error_at_the_arguments_field() {
        let live = Live::of(of(Vec::new()));
        let mut app = app();
        let cx = live.open(&mut app);
        tap(cx, "Add command");
        fill(cx, "Name", "My agent");
        fill(cx, "Executable", "/path/to/agent");
        fill(cx, "Arguments", "not json");
        tap(cx, "Save connection");
        // The focus is on it: what is typed goes in it.
        cx.simulate_input("!");
        settle(cx);
        assert!(value(cx, "Arguments").contains('!'));
        keys("backspace", cx);
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::Alert));
        reads(cx, "Use a JSON array");
        assert!(live.heard.saved.borrow().is_empty());
        live.change(|props| props.active = false, cx);
        assert!(named(cx, Role::Dialog, "Add an agent command").is_none());
        live.change(|props| props.active = true, cx);
        assert_eq!(value(cx, "Name"), "My agent");
        assert_eq!(value(cx, "Arguments"), "not json");
    }

    #[test]
    fn keeps_an_unavailable_platform_out_of_connect_and_offers_a_retry_offline() {
        let mut props = of(vec![agent("goose", "Goose", None)]);
        props.problem = Some("The registry could not be reached.".into());
        let live = Live::of(props);
        let mut app = app();
        let cx = live.open(&mut app);
        tap(cx, "Browse agents");
        let connect = named(cx, Role::Button, "Connect Goose").expect("Connect Goose");
        assert!(connect.node.is_disabled());
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::Alert));
        reads(cx, "could not be reached");
        let refresh = named(cx, Role::Button, "Refresh registry").expect("Refresh registry");
        assert!(!refresh.node.is_disabled());
    }

    #[test]
    fn explains_a_qualification_blocker_not_as_a_missing_platform() {
        let mut blocked = agent("goose", "Goose", None);
        blocked.problem = Some("This agent’s Script tool bypasses permissions.".into());
        let live = Live::of(of(vec![blocked]));
        let mut app = app();
        let cx = live.open(&mut app);
        tap(cx, "Browse agents");
        reads(cx, "This agent’s Script tool bypasses permissions.");
        unread(cx, "No distribution for this device");
        let connect = named(cx, Role::Button, "Connect Goose").expect("Connect Goose");
        assert!(connect.node.is_disabled());
    }

    #[test]
    fn opens_a_guide_and_keeps_the_custom_command_while_the_registry_refreshes() {
        let mut other = agent("other", "Other", Some("goose"));
        (other.guide, other.version) = (None, None);
        let mut props = of(vec![goose(), other]);
        props.refreshing = true;
        let live = Live::of(props);
        let mut app = app();
        let cx = live.open(&mut app);
        tap(cx, "Browse agents");
        assert!(
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::Status)
        );
        let guides = nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Button && node.node.label() == Some("Setup"))
            .count();
        assert_eq!(guides, 1);
        tap(cx, "Setup");
        assert_eq!(*live.guided.borrow(), ["https://example.test/setup"]);
        tap(cx, "Use a custom command");
        assert!(named(cx, Role::Dialog, "Add an agent command").is_some());
        tap(cx, "Close");
        assert!(
            nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Dialog)
        );
    }

    #[test]
    fn edits_a_connection_in_place_after_its_check_failed() {
        let connection = AcpConnectionDraft {
            mode: Some("approve".into()),
            reader_mode: Some("read".into()),
            mode_option: "mode".into(),
            effort_option: Some("effort".into()),
            env: None,
            ..drafted(Some(&goose()), "acp-goose".into())
        };
        let mut props = of(Vec::new());
        props.connections = vec![SavedAcpConnection {
            connection: connection.clone(),
            state: AcpCheckState::Failed,
            reason: Some("Sign in first.".into()),
            version: Some("1.2.3".into()),
        }];
        let live = Live::of(props);
        let mut app = app();
        let cx = live.open(&mut app);
        reads(cx, "Compatibility check failed · 1.2.3");
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::Alert));
        reads(cx, "Sign in first.");
        tap(cx, "Edit");
        assert_eq!(value(cx, "Executable"), "goose");
        fill(cx, "Executable", " /opt/goose ");
        fill(cx, "Mode for reading", "");
        tap(cx, "Save connection");
        assert_eq!(
            *live.heard.saved.borrow(),
            [AcpConnectionDraft {
                command: "/opt/goose".into(),
                reader_mode: None,
                env: Some(BTreeMap::new()),
                ..connection
            }]
        );
        let done = live.done.borrow_mut().take().expect("what closes it");
        cx.update(|_, cx| done(cx));
        settle(cx);
        assert!(
            nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Dialog)
        );
    }

    #[test]
    fn opens_the_advanced_section_at_a_wrong_option_or_variable_and_saves_only_valid_values() {
        let live = Live::of(of(Vec::new()));
        let mut app = app();
        let cx = live.open(&mut app);
        tap(cx, "Add command");
        // The field the failed save focuses takes what is typed next.
        let takes = |cx: &mut VisualTestContext, name: &str| {
            cx.simulate_input("~");
            settle(cx);
            let took = value(cx, name).contains('~');
            keys("backspace", cx);
            settle(cx);
            took
        };
        let described = |cx: &mut VisualTestContext, name: &str| {
            field(cx, name)
                .node
                .description()
                .unwrap_or_default()
                .to_owned()
        };
        tap(cx, "Save connection");
        assert!(takes(cx, "Name"));
        fill(cx, "Name", " My agent ");
        tap(cx, "Save connection");
        assert!(takes(cx, "Executable"));
        fill(cx, "Executable", "agent");
        fill(cx, "Arguments", r#"["acp", 1]"#);
        tap(cx, "Save connection");
        assert!(takes(cx, "Arguments"));
        assert_eq!(
            described(cx, "Arguments"),
            "Each argument must be a string in a JSON array."
        );
        fill(cx, "Arguments", r#"["acp"]"#);
        tap(cx, "Session options");
        fill(cx, "Options to keep fixed", "{");
        tap(cx, "Session options");
        tap(cx, "Save connection");
        assert!(
            takes(cx, "Options to keep fixed"),
            "open at it, and focused"
        );
        fill(cx, "Options to keep fixed", r#"{"model": 1}"#);
        tap(cx, "Save connection");
        assert_eq!(
            described(cx, "Options to keep fixed"),
            "Each held option needs a string value."
        );
        fill(cx, "Options to keep fixed", r#"{"model": "large"}"#);
        fill(cx, "Environment variables", "{");
        tap(cx, "Save connection");
        assert!(takes(cx, "Environment variables"));
        assert_eq!(
            described(cx, "Environment variables"),
            "Use a JSON object of environment variables and values."
        );
        fill(cx, "Environment variables", r#"{"bad-name": "yes"}"#);
        tap(cx, "Save connection");
        assert_eq!(
            described(cx, "Environment variables"),
            "Each environment variable needs a valid name and a string value."
        );
        assert!(live.heard.saved.borrow().is_empty());
        fill(cx, "Environment variables", r#"{"AGENT_DEBUG": "0"}"#);
        tap(cx, "Save connection");
        let saved = live.heard.saved.borrow();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "My agent");
        assert_eq!(saved[0].args, ["acp"]);
        assert_eq!(
            saved[0].held.get("model").map(String::as_str),
            Some("large")
        );
        assert_eq!(
            saved[0]
                .env
                .as_ref()
                .and_then(|env| env.get("AGENT_DEBUG"))
                .map(String::as_str),
            Some("0")
        );
    }
}
