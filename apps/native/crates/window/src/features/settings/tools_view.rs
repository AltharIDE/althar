//! Settings › MCP servers and Settings › Skills (`features/settings/agents/ToolSections.tsx`, `ToolItem.tsx` and
//! `SameEverywhere.tsx`, ADR-097): the person's own as modules, and under them, Same servers (or skills) everywhere; then,
//! for servers, those often added, each a press from the form filled in, and a repository's own in a section of its own. A
//! module's switch gives it to every role or none; pressed, it opens in place of the page.
//!
//! On a workspace elsewhere, what this computer has that it hasn't heads the section ([`super::from_this_computer`]).

use std::collections::HashSet;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_contract::{
    AgentStatus, AgentTools, Lane, ServerDetail, SyncView, SyncedAgent, ToolFailure, ToolRow, calls,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::brands::Brand;
use althar_kit::foundations::{BrandMark, Icon, IconName};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Dialog, HeadingLevel, IconButton, IconButtonSize, Problem,
    Switch,
};
use althar_kit_setup::tool_tiles::{
    AddServerDialog, AddSkillDialog, Failed, Reach, ServerSheet, ServerStarter, ServerTileModel,
    SkillSheet, SkillTileModel, SyncKind, TOOL_ROLES, TileTone, ToolAgentView, ToolHereState,
    ToolProjectView, ToolSyncChange, ToolSyncModel, reach_of, server_starters, server_waits,
};
use althar_kit_setup::{
    Bit, Said, SettingDrill, SettingGroup, SettingInfo, SettingItem, SettingItems, SettingList,
    SettingNote, SettingRow, SettingSwitch, SkillReviewModel, SkillsFound,
};
use althar_words::dates::{self, Day};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, ParentElement,
    Role, SharedString, StatefulInteractiveElement as _, Window, div,
};
use jiff::Timestamp;
use serde_json::{Value, json};

use super::agent_tools::{AgentToolsModel, Tool};
use super::choices::alike;
use super::from_this_computer::FromThisComputer;
use super::from_this_computer_view;
use super::skills::{SkillsModel, installs_over};
use crate::features::start::model::StartModel;
use crate::host::ToolsHere;
use crate::model::{Scope, State};
use crate::shared::calls::server_brand;
use crate::shared::window::pending_view::part_pending;
use crate::views::brands::service_mark;

static STYLES: Module = Module::new("renderer/features/settings/agents/ToolSections.module.css");

/// The three agents whose own files Althar reads, keyed as the runtime keys them, with the id the registry gives each.
const SYNCED: [(&str, &str, &str, Brand); 3] = [
    ("claude", "claude-code", "Claude Code", Brand::ClaudeCode),
    ("codex", "codex", "Codex", Brand::Codex),
    ("opencode", "opencode", "OpenCode", Brand::OpenCode),
];

/// What the tools call an agent, by its id; none for one whose setup isn't kept in step.
pub(super) fn synced_as(agent_id: &str) -> Option<&'static str> {
    (SYNCED.into_iter())
        .find(|(_, agent, _, _)| *agent == agent_id)
        .map(|(id, _, _, _)| id)
}

/// What is open in place of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Open {
    One(String),
    /// What sync changed.
    Changes,
}

/// A question before sync goes on, or off.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asking {
    On,
    Off,
}

#[derive(Default)]
struct Inner {
    open: Option<Open>,
    /// The module last come back from, by its key, with its name's focus, which opened it.
    back: Option<(String, FocusHandle)>,
    /// The form to add a server, filled in from one often added.
    adding: Option<Option<ServerStarter>>,
    add_error: Option<String>,
    /// The one Remove… was pressed for, by its key.
    asking: Option<String>,
    removing: bool,
    remove_error: Option<String>,
    sync: Option<Asking>,
    /// The server open, read: each agent's own file.
    detail: Option<Watch<ServerDetail>>,
}

/// One of the two sections, as it stands.
pub struct ToolsSection {
    kind: Tool,
    model: Rc<AgentToolsModel>,
    skills: Option<Rc<SkillsModel>>,
    start: Rc<StartModel>,
    /// The workspace, by name, where it is another computer's.
    elsewhere: Option<String>,
    /// What this computer has that the workspace hasn't, where it is another computer's.
    here: Option<Rc<FromThisComputer>>,
    inner: State<Inner>,
}

/// A tool's key: a repository's own is told from the person's of the same name.
fn tool_id(row: &ToolRow) -> String {
    match &row.repository {
        None => row.name.clone(),
        Some(repository) => format!("{repository}:{}", row.name),
    }
}

fn failed_of(failure: &Option<ToolFailure>) -> Option<Failed> {
    failure.as_ref().map(|failure| Failed {
        agent: failure
            .agent
            .as_ref()
            .and_then(alike::<_, String>)
            .map(Into::into),
        why: failure.why.clone().into(),
        loads: Some(failure.loads == Some(true)),
    })
}

/// A row as the kit's model of it: the fields both have, as the wire says them.
fn row_as(row: &ToolRow, more: Value) -> Value {
    let mut all = json!({
        "id": tool_id(row), "name": row.name, "roles": row.roles, "offIn": row.off_in,
        "repository": row.repository, "here": row.here, "signIn": row.sign_in, "failed": null,
    });
    if let (Some(all), Value::Object(more)) = (all.as_object_mut(), more) {
        all.extend(more);
    }
    all
}

fn server_tile(row: &ToolRow) -> Option<ServerTileModel> {
    let mut tile: ServerTileModel =
        serde_json::from_value(row_as(row, json!({ "runs": row.about }))).ok()?;
    tile.brand = server_brand(&row.name).map(service_mark);
    tile.failed = failed_of(&row.failed);
    Some(tile)
}

fn skill_tile(row: &ToolRow, update: bool) -> Option<SkillTileModel> {
    let more = json!({
        "about": row.about, "home": row.home, "from": row.from.as_ref().map(|from| from.repo.clone()), "update": update,
    });
    let mut tile: SkillTileModel = serde_json::from_value(row_as(row, more)).ok()?;
    tile.failed = failed_of(&row.failed);
    Some(tile)
}

/// When a line under What it changed happened, as the page says it: 21 Dec.
fn since_when(at: &str) -> String {
    at.parse::<Timestamp>().map_or_else(
        |_| at.to_owned(),
        |at| {
            let there = jiff::tz::TimeZone::system().to_datetime(at);
            dates::day(there.date(), Day::Month)
        },
    )
}

fn sync_of(view: &SyncView) -> ToolSyncModel {
    let changes: Vec<ToolSyncChange> = view
        .since
        .iter()
        .filter_map(|one| {
            let mut change: ToolSyncChange = alike(one)?;
            change.at = since_when(&one.at).into();
            Some(change)
        })
        .collect();
    ToolSyncModel {
        on: view.on,
        targets: view.targets.iter().filter_map(alike).collect(),
        changes: Some(changes),
        errors: Some(view.errors.iter().cloned().map(Into::into).collect()),
    }
}

/// The person's agents, each with where it keeps its servers and skills and whether it is here and signed in.
fn agents_of(tools: Option<&AgentTools>, status: &[AgentStatus]) -> Vec<ToolAgentView> {
    SYNCED
        .into_iter()
        .map(|(id, agent, name, brand)| {
            let place = tools.and_then(|tools| {
                tools
                    .places
                    .iter()
                    .find(|place| alike::<_, String>(&place.agent).as_deref() == Some(id))
            });
            let here = status.iter().find(|one| one.id == agent);
            ToolAgentView {
                id: id.into(),
                name: name.into(),
                brand: Some(brand),
                file: place
                    .map(|place| place.file.clone())
                    .unwrap_or_default()
                    .into(),
                folder: place
                    .map(|place| place.folder.clone())
                    .unwrap_or_default()
                    .into(),
                signed_in: Some(here.is_some_and(|here| {
                    here.installed && here.sign_in == althar_contract::SignIn::SignedIn
                })),
            }
        })
        .collect()
}

/// What a server runs or calls, short: its address without the scheme, or its command.
fn short_runs(runs: &str) -> String {
    let runs = runs
        .strip_prefix("https://")
        .or_else(|| runs.strip_prefix("http://"))
        .unwrap_or(runs);
    runs.strip_suffix('/').unwrap_or(runs).to_owned()
}

/// The person's agents that have it, by name: set up by the person, added by Althar, or run its own way.
fn holders_of(
    here: &std::collections::BTreeMap<SharedString, ToolHereState>,
    agents: &[ToolAgentView],
) -> Vec<String> {
    agents
        .iter()
        .filter(|agent| {
            matches!(
                here.get(&agent.id),
                Some(ToolHereState::In | ToolHereState::Added | ToolHereState::Differs)
            )
        })
        .map(|agent| agent.name.to_string())
        .collect()
}

fn and(names: &[String]) -> String {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    words().kit.setup.tool_words.and(&names)
}

/// The repositories that hold any of their own, each once.
fn repositories<T: Reach>(all: &[T]) -> Vec<SharedString> {
    let mut each: Vec<SharedString> = Vec::new();
    for repository in all.iter().filter_map(Reach::repository) {
        if !each.contains(repository) {
            each.push(repository.clone());
        }
    }
    each
}

/// A module's picture: the product's mark, else the name's first letter.
fn picture(name: &str, brand: Option<Brand>) -> AnyElement {
    match brand {
        Some(brand) => BrandMark::new(brand).size(16.).into_any_element(),
        None => el(&STYLES, "letter")
            .tag("span")
            .text(name.chars().take(1).collect::<String>().to_uppercase())
            .into_any_element(),
    }
}

fn waits(item: SettingItem, tone: TileTone, said: impl Into<SharedString>) -> SettingItem {
    let class = match tone {
        TileTone::Failed => "failed",
        TileTone::Yours => "yours",
    };
    let said = said.into();
    let line = el(&STYLES, class).tag("span").text(said.clone());
    item.detail_saying(said, Said::element(line))
}

fn names_of(agents: &[ToolAgentView], ids: &[SharedString]) -> Vec<String> {
    ids.iter()
        .map(|id| {
            agents
                .iter()
                .find(|agent| agent.id == *id)
                .map_or_else(|| id.to_string(), |agent| agent.name.to_string())
        })
        .collect()
}

/// A change in words: You added notion to Claude Code. Copied to Codex and OpenCode.
fn change_said(change: &ToolSyncChange, agents: &[ToolAgentView]) -> String {
    let t = &words().kit.setup.server_tiles;
    let from = names_of(agents, std::slice::from_ref(&change.from)).join("");
    match change.kind {
        SyncKind::Copied => t.copied(&change.name, &from, &and(&names_of(agents, &change.to))),
        SyncKind::TookOut => t.took_out(&change.name, &from),
    }
}

/// What a module needs, whichever it is.
struct Item {
    id: SharedString,
    name: SharedString,
    repository: Option<SharedString>,
    on: bool,
    holders: Vec<String>,
    removes: bool,
    drawn: SettingItem,
}

impl ToolsSection {
    pub fn new(
        kind: Tool,
        start: Rc<StartModel>,
        elsewhere: Option<String>,
        tools_here: Option<Rc<dyn ToolsHere>>,
        scope: &Scope,
    ) -> Rc<ToolsSection> {
        let workspace = start.workspace().clone();
        let here = (elsewhere.clone().zip(tools_here))
            .map(|(home, host)| FromThisComputer::new(kind, workspace.clone(), host, home, scope));
        Rc::new(ToolsSection {
            model: AgentToolsModel::new(workspace.clone(), kind == Tool::Server, scope),
            skills: (kind == Tool::Skill).then(|| SkillsModel::new(workspace, scope)),
            kind,
            start,
            elsewhere,
            here,
            inner: State::new(Inner::default(), scope),
        })
    }

    fn open(self: &Rc<Self>, open: Option<Open>) {
        let detail = match (&open, self.kind) {
            (Some(Open::One(id)), Tool::Server) => {
                let tools = self.model.tools();
                let row = tools
                    .iter()
                    .flat_map(|tools| &tools.servers)
                    .find(|row| tool_id(row) == *id);
                row.map(|row| {
                    let told = self.inner.scope().clone();
                    self.start.workspace().reads().watch(
                        &keys::server_detail(&row.name, row.repository.as_deref()),
                        true,
                        move || told.changed(),
                    )
                })
            }
            _ => None,
        };
        self.inner.update(|inner| {
            inner.open = open;
            inner.detail = detail;
            inner.remove_error = None;
        });
    }

    /// Back from one opened: focus goes to the module it came from, to its name, which opened it.
    fn back(self: &Rc<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let me = self.clone();
        move |window, cx| {
            let from = me.inner.get().open.clone();
            me.open(None);
            if let Some(Open::One(id)) = from {
                let focus = cx.focus_handle();
                me.inner
                    .update(|inner| inner.back = Some((id, focus.clone())));
                window.focus(&focus, cx);
            }
        }
    }

    fn act(
        self: &Rc<Self>,
        act: impl Fn(&Rc<ToolsSection>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let me = self.clone();
        move |_, _| act(&me)
    }

    fn press(
        self: &Rc<Self>,
        act: impl Fn(&Rc<ToolsSection>) + 'static,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        let me = self.clone();
        move |_, _, _| act(&me)
    }

    /// Takes a server out of every agent that has it: the question stays, busy, until it has, and says what it couldn't.
    fn remove_server(self: &Rc<Self>, name: &str) {
        self.inner.update(|inner| {
            inner.removing = true;
            inner.remove_error = None;
        });
        let removing = self.model.remove(name);
        let inner = self.inner.clone();
        self.inner.scope().detach(async move {
            let failed = removing.await;
            inner.update(|inner| {
                inner.removing = false;
                if failed.is_none() {
                    inner.asking = None;
                    inner.open = None;
                    inner.detail = None;
                }
                inner.remove_error = failed;
            });
        });
    }

    fn projects(&self) -> Vec<ToolProjectView> {
        self.start
            .projects()
            .unwrap_or_default()
            .iter()
            .filter_map(|project| {
                serde_json::from_value(
                    json!({ "id": project.id, "name": project.name, "ink": project.ink }),
                )
                .ok()
            })
            .collect()
    }

    /// The section.
    pub fn draw(self: &Rc<Self>) -> Vec<AnyElement> {
        self.model.look();
        let t = &words().app.settings.setting;
        let tools = self.model.tools();
        let quiet = |words: &'static str| {
            vec![el(&STYLES, "quiet").tag("p").text(words).into_any_element()]
        };
        let on = tools.as_ref().is_none_or(|tools| tools.enabled);
        if let Some(skills) = &self.skills {
            skills.look();
            let store = skills.list();
            if !on && store.is_none_or(|store| !store.enabled) {
                return quiet(t.skills_off);
            }
        } else if !on {
            return quiet(t.agent_tools_off);
        }
        let agents = agents_of(tools.as_deref(), &self.start.agents().unwrap_or_default());
        let projects = self.projects();
        let mut parts: Vec<AnyElement> = Vec::new();
        let said = self.model.error().or_else(|| {
            let skills = self.skills.as_ref()?;
            (!skills.reviewing()).then(|| skills.error()).flatten()
        });
        parts.extend(said.map(|said| Problem::new("tools-failed", said).into_any_element()));
        parts.extend(self.from_here(tools.as_ref(), &agents));
        let unread = self
            .skills
            .as_ref()
            .and_then(|skills| skills.unread())
            .or_else(|| self.model.unread());
        match (tools, unread) {
            (None, Some(why)) => {
                let home = self.elsewhere.as_deref();
                let said = match self.kind {
                    Tool::Server => t.servers_unread(home, &why),
                    Tool::Skill => t.skills_unread(home, &why),
                };
                parts.push(
                    Problem::new("tools-unread", said)
                        .action(
                            Button::new("tools-retry", words().kit.setup.tool_words.retry)
                                .size(ButtonSize::Small)
                                .icon(IconName::Reload)
                                .on_click(self.press(|me| {
                                    me.model.reload();
                                    if let Some(skills) = &me.skills {
                                        skills.reload();
                                    }
                                })),
                        )
                        .into_any_element(),
                );
            }
            (Some(tools), _) => match self.kind {
                Tool::Server => parts.extend(self.servers(&tools, &agents, &projects)),
                Tool::Skill => parts.extend(self.skills(&tools, &agents, &projects)),
            },
            (None, None) => parts.push(
                part_pending("tools-reading", words().app.shared.pending.page).into_any_element(),
            ),
        }
        parts
    }

    /// What this computer has that the workspace hasn't, once the workspace has said what it has.
    fn from_here(
        self: &Rc<Self>,
        tools: Option<&Rc<AgentTools>>,
        agents: &[ToolAgentView],
    ) -> Option<AnyElement> {
        let here = self.here.clone()?;
        let line = here.line(&self.own(tools?))?;
        let signed_in: Vec<SyncedAgent> = (agents.iter())
            .filter(|agent| agent.signed_in == Some(true))
            .filter_map(|agent| serde_json::from_value(json!(agent.id.as_ref())).ok())
            .collect();
        let me = self.clone();
        Some(from_this_computer_view::line(line, move |_| {
            let Some(tools) = me.model.tools() else {
                return;
            };
            let reads = me.clone();
            here.add(&me.own(&tools), signed_in.clone(), move || {
                reads.model.reload();
                if let Some(skills) = &reads.skills {
                    skills.reload();
                }
            });
        }))
    }

    /// The person's own there, by name: one of a project's repositories of the same name isn't the same.
    fn own<'a>(&self, tools: &'a AgentTools) -> HashSet<&'a str> {
        let rows = match self.kind {
            Tool::Server => &tools.servers,
            Tool::Skill => &tools.skills,
        };
        (rows.iter())
            .filter(|row| row.repository.is_none())
            .map(|row| row.name.as_str())
            .collect()
    }

    /// A module, with its switch, Remove… on hover where it is the person's own, and the way in.
    fn item(self: &Rc<Self>, item: Item, agents: &[ToolAgentView]) -> SettingItem {
        let t = &words().app.settings.tool_item;
        let aside = match item.holders.len() {
            0 => None,
            all if all == agents.len() && all > 1 => Some(t.every.to_owned()),
            _ => Some(and(&item.holders)),
        };
        let kind = self.kind;
        let (me, name, repository) = (self.clone(), item.name.clone(), item.repository);
        let opened = item.id.to_string();
        let mut drawn = item
            .drawn
            .control(
                Switch::new((ElementId::from("tool-on"), item.id.clone()), item.on)
                    .label(item.name.clone())
                    .on_change(move |on, _, _| {
                        let roles: Vec<&str> = TOOL_ROLES.iter().map(|role| role.name()).collect();
                        let roles = if on { roles.as_slice() } else { &[] };
                        let repository = repository.as_ref().map(|one| one.as_ref());
                        me.model.set_roles(kind, &name, repository, roles);
                    }),
            )
            .on_open(self.act(move |me| me.open(Some(Open::One(opened.clone())))));
        if let Some((id, focus)) = &self.inner.get().back
            && *id == item.id.as_ref()
        {
            drawn = drawn.focus(focus);
        }
        if let Some(aside) = aside {
            drawn = drawn.aside(aside);
        }
        if item.removes {
            let id = item.id.to_string();
            drawn = drawn.actions(
                IconButton::new(
                    (ElementId::from("tool-remove"), item.id),
                    IconName::Close,
                    t.remove(&item.name),
                )
                .size(IconButtonSize::Small)
                .on_click(self.press(move |me| {
                    me.inner.update(|inner| {
                        inner.remove_error = None;
                        inner.asking = Some(id.clone());
                    });
                })),
            );
        }
        drawn
    }

    /// None yet: one quiet line, and under its ⓘ how they get here and where each agent keeps its own.
    fn none(&self, agents: &[ToolAgentView]) -> AnyElement {
        let t = &words().app.settings.tool_item;
        let (none, about, label) = match self.kind {
            Tool::Server => (t.servers.none, t.servers.r#where, t.servers.where_label),
            Tool::Skill => (t.skills.none, t.skills.r#where, t.skills.where_label),
        };
        let mut places = el(&STYLES, "places").tag("dl");
        for agent in agents {
            let place = match self.kind {
                Tool::Server => agent.file.clone(),
                Tool::Skill => agent.folder.clone(),
            };
            if place.is_empty() {
                continue;
            }
            let mut name = El::new().tag("dt");
            name = match agent.brand {
                Some(brand) => name.glyph(BrandMark::new(brand).size(12.)),
                None => name.glyph(Icon::new(IconName::Plug).size(12.)),
            };
            places = places.child(
                el(&STYLES, "place")
                    .child(name.text(agent.name.clone()))
                    .child(El::new().tag("dd").text(place)),
            );
        }
        let card = El::new().child(El::new().text(about)).child(places);
        SettingNote::new(Said::Line(vec![
            Bit::Words(format!("{none} ").into()),
            Bit::Inline(
                SettingInfo::new("tools-where", Said::element(card))
                    .label(label)
                    .words(about)
                    .into_any_element(),
            ),
        ]))
        .into_any_element()
    }

    /* ---- the servers ---- */

    fn servers(
        self: &Rc<Self>,
        tools: &AgentTools,
        agents: &[ToolAgentView],
        projects: &[ToolProjectView],
    ) -> Vec<AnyElement> {
        let t = &words().app.settings.tool_item.servers;
        let servers: Vec<ServerTileModel> = tools.servers.iter().filter_map(server_tile).collect();
        let sync = sync_of(&tools.server_sync);
        let open = self.inner.get().open.clone();
        match open {
            Some(Open::Changes) => return vec![self.changes(&sync, agents)],
            Some(Open::One(id)) => {
                if let Some(server) = servers.iter().find(|one| one.id.as_ref() == id) {
                    return vec![self.server(server.clone(), agents, projects, sync.on)];
                }
            }
            None => {}
        }
        // What waits first sorts it first: failed, then what waits on the person, then by name.
        let sorted = |repository: Option<&SharedString>| {
            let mut list: Vec<&ServerTileModel> = servers
                .iter()
                .filter(|one| one.repository.as_ref() == repository)
                .collect();
            list.sort_by_key(|one| {
                let rank = match server_waits(one, agents, sync.on) {
                    Some((TileTone::Failed, _)) => 0,
                    Some(_) => 1,
                    None => 2,
                };
                (rank, one.name.to_lowercase())
            });
            list.into_iter()
                .map(|one| self.server_item(one, agents, projects, sync.on))
                .collect::<Vec<_>>()
        };
        let yours = sorted(None);
        // Those often added the person hasn't, each a press from the form filled in; with none left, the section adds one.
        let starters: Vec<ServerStarter> = server_starters()
            .into_iter()
            .filter(|one| {
                !servers
                    .iter()
                    .any(|it| it.repository.is_none() && it.name == one.name)
            })
            .collect();
        let add = |id: &'static str, words: &'static str| {
            Button::new(id, words)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .icon(IconName::Plus)
                .on_click(self.press(|me| me.start_adding(None)))
        };
        let mut group = SettingGroup::new("servers", t.title);
        if starters.is_empty() {
            group = group.action(add("servers-add", t.add));
        }
        group = if yours.is_empty() {
            group.child(self.none(agents))
        } else {
            group.child(
                SettingItems::new("servers-list")
                    .label(t.title)
                    .items(yours),
            )
        };
        let mut parts = vec![
            group
                .children(self.same_everywhere(&sync, agents))
                .into_any_element(),
        ];
        if !starters.is_empty() {
            let rows: Vec<SettingItem> = starters
                .into_iter()
                .map(|starter| {
                    let label = words().kit.setup.server_tiles.add_starter(&starter.name);
                    let filled = starter.clone();
                    SettingItem::new(
                        (ElementId::from("starter"), starter.name.clone()),
                        starter.name.clone(),
                    )
                    .mark(picture(&starter.name, starter.brand))
                    .detail(short_runs(&starter.runs))
                    .mono(true)
                    .control(
                        Button::new(
                            (ElementId::from("starter-add"), starter.name.clone()),
                            t.add_one,
                        )
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .icon(IconName::Plus)
                        .aria_label(label)
                        .on_click(self.press(move |me| me.start_adding(Some(filled.clone())))),
                    )
                })
                .collect();
            parts.push(
                SettingGroup::new("starters", t.starters)
                    .note(t.starters_note)
                    .action(add("servers-another", t.another))
                    .child(
                        SettingItems::new("starters-list")
                            .label(t.starters)
                            .items(rows),
                    )
                    .into_any_element(),
            );
        }
        for repository in repositories(&servers) {
            parts.push(self.repository(
                &repository,
                t.file_note,
                projects,
                sorted(Some(&repository)),
            ));
        }
        parts.extend(self.adding_dialog(&servers, agents, sync.on));
        let asked = self.inner.get().asking.clone();
        if let Some(server) = servers
            .iter()
            .find(|one| Some(one.id.as_ref()) == asked.as_deref())
        {
            parts.push(self.remove_dialog(server, agents));
        }
        parts
    }

    fn server_item(
        self: &Rc<Self>,
        server: &ServerTileModel,
        agents: &[ToolAgentView],
        projects: &[ToolProjectView],
        sync: bool,
    ) -> SettingItem {
        let runs = short_runs(&server.runs);
        let mut drawn = SettingItem::new(
            (ElementId::from("server"), server.id.clone()),
            server.name.clone(),
        )
        .mark(picture(&server.name, server.brand));
        // Who gets it, where that differs from every role in every project; nothing while it is off, as its switch says.
        let reach = match server.roles.is_empty() {
            true => String::new(),
            false => reach_of(server, projects, &words().kit.setup.tool_words),
        };
        drawn = match server_waits(server, agents, sync) {
            Some((tone, said)) => waits(drawn, tone, said),
            None if reach.is_empty() => drawn.detail(runs).mono(true),
            None => {
                let heard = format!("{reach} · {runs}");
                let line = vec![
                    Bit::Words(format!("{reach} · ").into()),
                    Bit::Span(Box::new(el(&STYLES, "code").tag("code").text(runs))),
                ];
                drawn.detail_saying(heard, Said::Line(line))
            }
        };
        self.item(
            Item {
                id: server.id.clone(),
                name: server.name.clone(),
                repository: server.repository.clone(),
                on: !server.roles.is_empty(),
                holders: holders_of(&server.here, agents),
                removes: server.repository.is_none(),
                drawn,
            },
            agents,
        )
    }

    fn repository(
        &self,
        repository: &SharedString,
        note: &'static str,
        projects: &[ToolProjectView],
        rows: Vec<SettingItem>,
    ) -> AnyElement {
        let name = projects
            .iter()
            .find(|project| project.id == *repository)
            .map_or_else(|| repository.clone(), |project| project.name.clone());
        let title = words().kit.setup.tool_words.in_repository(&name);
        SettingGroup::new(
            (ElementId::from("repository"), repository.clone()),
            title.clone(),
        )
        .note(note)
        .child(
            SettingItems::new((ElementId::from("repository-list"), repository.clone()))
                .label(title)
                .items(rows),
        )
        .into_any_element()
    }

    /// An opened server: each agent's own file, read when it opens, and its tools counted.
    fn server(
        self: &Rc<Self>,
        server: ServerTileModel,
        agents: &[ToolAgentView],
        projects: &[ToolProjectView],
        sync: bool,
    ) -> AnyElement {
        let (detail, unread, reads) = self.inner.read(|inner| {
            let watch = inner.detail.as_ref();
            (
                watch.and_then(Watch::data),
                watch
                    .and_then(Watch::failed)
                    .map(|failed| SharedString::from(failed.words())),
                (inner.removing, inner.remove_error.clone()),
            )
        });
        let files = detail
            .as_ref()
            .map(|detail| detail.files.iter().filter_map(alike).collect());
        let own = server.repository.is_none();
        let (name, repository) = (server.name.to_string(), server.repository.clone());
        let named = || name.clone();
        let (roles_name, project_name) = (named(), named());
        let (me, projecting) = (self.clone(), self.clone());
        let (detail_name, detail_repository) = (named(), repository.clone());
        let mut sheet = ServerSheet::new(
            "server-open",
            server,
            agents.to_vec(),
            projects.to_vec(),
            sync,
            files,
        )
        .heading_level(HeadingLevel::H2)
        .files_error(unread)
        .on_retry_files(self.act(move |me| {
            let read = keys::server_detail(&detail_name, detail_repository.as_deref());
            me.start
                .workspace()
                .reads()
                .invalidate(&read.key, Again::All, Lane::Immediate);
        }))
        .tools(
            detail
                .and_then(|detail| detail.tools)
                .and_then(|tools| u32::try_from(tools).ok()),
        )
        .back(words().app.settings.tool_item.servers.back)
        .on_back(self.back())
        .on_roles(move |roles, _, _| {
            let roles: Vec<&str> = roles.iter().map(|role| role.name()).collect();
            me.model
                .set_roles(Tool::Server, &roles_name, repository.as_deref(), &roles);
        })
        .on_project(move |project, on, _, _| {
            projecting
                .model
                .set_in_project(Tool::Server, &project_name, project, on);
        })
        .removing(reads.0)
        .remove_error(reads.1.map(Into::into));
        if own {
            let (keeping, keep_name) = (self.clone(), named());
            let (picking, pick_name) = (self.clone(), named());
            let remove_name = named();
            sheet = sheet
                .on_keep_out(move |agent, out, _, _| keeping.model.keep_out(&keep_name, agent, out))
                .on_use_way(move |agent, _, _| picking.model.pick_way(&pick_name, agent))
                .on_remove(self.act(move |me| me.remove_server(&remove_name)));
            // A sign-in runs the agent's own command where it is: another computer's window has none to open.
            if self.model.can::<calls::SignInToolServer>() {
                let signing = self.clone();
                sheet = sheet.on_sign_in(move |agent, _, _| signing.model.sign_in(&name, agent));
            }
        }
        sheet.into_any_element()
    }

    fn start_adding(&self, starter: Option<ServerStarter>) {
        self.inner.update(|inner| {
            inner.add_error = None;
            inner.adding = Some(starter);
        });
    }

    fn adding_dialog(
        self: &Rc<Self>,
        servers: &[ServerTileModel],
        agents: &[ToolAgentView],
        sync: bool,
    ) -> Option<AnyElement> {
        let (starter, error) = self
            .inner
            .read(|inner| Some((inner.adding.clone()?, inner.add_error.clone())))?;
        let taken = servers
            .iter()
            .filter(|one| one.repository.is_none())
            .map(|one| one.name.clone())
            .collect();
        let me = self.clone();
        Some(
            AddServerDialog::new(
                "add-server",
                sync,
                agents.to_vec(),
                self.act(|me| me.inner.update(|inner| inner.adding = None)),
            )
            .start(starter)
            .taken(taken)
            .busy(self.model.busy())
            .error(error.map(Into::into))
            .on_add(move |server, agents, _, _| {
                me.inner.update(|inner| inner.add_error = None);
                let words = |one: &Option<SharedString>| one.as_ref().map(ToString::to_string);
                let mut asked = json!({ "name": server.name.to_string() });
                for (key, value) in [
                    ("url", words(&server.url).map(Value::from)),
                    ("command", words(&server.command).map(Value::from)),
                    ("args", server.args.as_ref().map(|args| strings(args))),
                    ("env", server.env.as_ref().map(pairs)),
                    ("headers", server.headers.as_ref().map(pairs)),
                ] {
                    if let Some(value) = value {
                        asked[key] = value;
                    }
                }
                let agents: Vec<String> = agents.iter().map(ToString::to_string).collect();
                let adding = me.model.add(&asked, &agents);
                let inner = me.inner.clone();
                me.inner.scope().detach(async move {
                    let failed = adding.await;
                    inner.update(|inner| {
                        if failed.is_none() {
                            inner.adding = None;
                        }
                        inner.add_error = failed;
                    });
                });
            })
            .into_any_element(),
        )
    }

    fn remove_dialog(
        self: &Rc<Self>,
        server: &ServerTileModel,
        agents: &[ToolAgentView],
    ) -> AnyElement {
        let t = &words().kit.setup.server_sheet;
        let (busy, error) = self
            .inner
            .read(|inner| (inner.removing, inner.remove_error.clone()));
        let holders = holders_of(&server.here, agents);
        let name = server.name.to_string();
        let shut = |me: &Rc<ToolsSection>| me.inner.update(|inner| inner.asking = None);
        let mut dialog = Dialog::new("remove-server", t.remove_title(&name), self.act(shut))
            .holding(busy)
            .actions([
                Button::new("remove-cancel", t.cancel)
                    .variant(ButtonVariant::Quiet)
                    .on_click(self.press(shut))
                    .into_any_element(),
                Button::new("remove-confirm", t.remove_confirm)
                    .variant(ButtonVariant::Danger)
                    .busy(busy)
                    .on_click(self.press(move |me| me.remove_server(&name)))
                    .into_any_element(),
            ]);
        if !holders.is_empty() {
            dialog = dialog.description(t.remove_from(&and(&holders)));
        }
        dialog
            .children(error.map(|error| Problem::new("remove-failed", error)))
            .into_any_element()
    }

    /* ---- the same everywhere ---- */

    /// Same servers (or skills) everywhere, What it changed while it changed something, and the questions on the way.
    fn same_everywhere(
        self: &Rc<Self>,
        sync: &ToolSyncModel,
        agents: &[ToolAgentView],
    ) -> Vec<AnyElement> {
        let t = &words().kit.setup.server_tiles;
        let own = &words().app.settings.tool_item;
        let (same, note) = match self.kind {
            Tool::Server => (t.same, own.servers.same_note),
            Tool::Skill => (words().kit.setup.skill_tiles.same, own.skills.same_note),
        };
        let kind = self.kind;
        let me = self.clone();
        let mut list = SettingList::new().rows(
            // The servers' says first what it writes where; the skills' only links, so it goes on at once.
            SettingSwitch::new("tools-same", same, sync.on, move |on, _, _| {
                match (on, kind) {
                    (true, Tool::Skill) => me.model.set_sync(kind, true, false),
                    (true, Tool::Server) => {
                        me.inner.update(|inner| inner.sync = Some(Asking::On));
                    }
                    (false, _) => me.inner.update(|inner| inner.sync = Some(Asking::Off)),
                }
            })
            .more(note),
        );
        let kept: Vec<&ToolSyncChange> = sync
            .changes
            .iter()
            .flatten()
            .filter(|one| !one.undone)
            .collect();
        if let (Tool::Server, Some(latest)) = (kind, kept.first()) {
            let show = self.press(|me| me.open(Some(Open::Changes)));
            list = list.rows(
                SettingRow::new(
                    "tools-changed",
                    format!("{} · {}", t.changed, kept.len()),
                    move |_, _, _| {
                        Button::new("tools-changed-show", own.show)
                            .variant(ButtonVariant::Quiet)
                            .size(ButtonSize::Small)
                            .aria_label(own.show_named(t.changed))
                            .on_click(show)
                            .into_any_element()
                    },
                )
                .note(format!("{} · {}", latest.at, change_said(latest, agents))),
            );
        }
        let mut parts = vec![list.into_any_element()];
        let errors: Vec<&str> = sync.errors.iter().flatten().map(AsRef::as_ref).collect();
        if !errors.is_empty() {
            parts.push(Problem::new("tools-sync-failed", errors.join(" ")).into_any_element());
        }
        match self.inner.get().sync {
            Some(Asking::On) => parts.push(self.sync_on(sync, agents)),
            Some(Asking::Off) => parts.push(self.sync_off(sync)),
            None => {}
        }
        parts
    }

    fn answer_sync(&self, answer: Option<(bool, bool)>) {
        self.inner.update(|inner| inner.sync = None);
        if let Some((on, take_back)) = answer {
            self.model.set_sync(self.kind, on, take_back);
        }
    }

    fn sync_on(self: &Rc<Self>, sync: &ToolSyncModel, agents: &[ToolAgentView]) -> AnyElement {
        let t = &words().kit.setup.server_tiles;
        let mut asked = el(&STYLES, "asked");
        if !sync.targets.is_empty() {
            let mut targets = el(&STYLES, "targets")
                .tag("ul")
                .on(div().id("sync-targets").role(Role::List))
                .observed();
            for target in &sync.targets {
                let agent = agents.iter().find(|one| one.id == target.agent);
                let mark = match agent.and_then(|agent| agent.brand) {
                    Some(brand) => BrandMark::new(brand).size(13.).into_any_element(),
                    None => Icon::new(IconName::Plug).size(13.).into_any_element(),
                };
                let adds: Vec<String> = target.adds.iter().map(ToString::to_string).collect();
                targets = targets.child(
                    el(&STYLES, "target")
                        .tag("li")
                        .on(div()
                            .id(SharedString::from(format!("sync-target-{}", target.agent)))
                            .role(Role::ListItem))
                        .observed()
                        .child(el(&STYLES, "targetMark").tag("span").element(mark))
                        .child(el(&STYLES, "targetName").tag("span").text(
                            agent.map_or_else(|| target.agent.clone(), |agent| agent.name.clone()),
                        ))
                        .child(
                            el(&STYLES, "targetWhere")
                                .tag("code")
                                .text(target.r#where.clone()),
                        )
                        .child(
                            el(&STYLES, "targetAdds")
                                .tag("span")
                                .text(match adds.is_empty() {
                                    true => t.nothing_to_add.to_owned(),
                                    false => t.adds(&and(&adds)),
                                }),
                        ),
                );
            }
            asked = asked.child(targets);
        }
        asked = asked.child(
            el(&STYLES, "leaves")
                .child(el(&STYLES, "leavesLabel").tag("span").text(t.leaves))
                .child(
                    el(&STYLES, "leaveList")
                        .tag("ul")
                        .on(div().id("sync-leaves").role(Role::List))
                        .observed()
                        .children(t.leave.iter().enumerate().map(|(at, line)| {
                            El::new()
                                .tag("li")
                                .on(div().id(("sync-leave", at)).role(Role::ListItem))
                                .observed()
                                .text(*line)
                        })),
                )
                .child(el(&STYLES, "quiet").tag("p").text(t.copy)),
        );
        Dialog::new("sync-on", t.keep_title, self.act(|me| me.answer_sync(None)))
            .description(format!("{} {}", t.keep_what, t.keep_later))
            .width(600.)
            .actions([
                Button::new("sync-cancel", t.cancel)
                    .variant(ButtonVariant::Quiet)
                    .on_click(self.press(|me| me.answer_sync(None)))
                    .into_any_element(),
                Button::new("sync-turn-on", t.turn_on)
                    .variant(ButtonVariant::Signal)
                    .on_click(self.press(|me| me.answer_sync(Some((true, false)))))
                    .into_any_element(),
            ])
            .child(asked)
            .into_any_element()
    }

    fn sync_off(self: &Rc<Self>, sync: &ToolSyncModel) -> AnyElement {
        let added: usize = sync.targets.iter().map(|target| target.adds.len()).sum();
        let (servers, skills) = (
            &words().kit.setup.server_tiles,
            &words().kit.setup.skill_tiles,
        );
        let (title, what, cancel, take_back, keep) = match self.kind {
            Tool::Server => (
                servers.off_title,
                servers.off_what(added as f64),
                servers.cancel,
                servers.take_back,
                servers.keep_them,
            ),
            Tool::Skill => (
                skills.off_title,
                skills.off_what(added as f64),
                skills.cancel,
                skills.take_back,
                skills.keep_them,
            ),
        };
        Dialog::new("sync-off", title, self.act(|me| me.answer_sync(None)))
            .description(what)
            .actions([
                Button::new("sync-cancel", cancel)
                    .variant(ButtonVariant::Quiet)
                    .on_click(self.press(|me| me.answer_sync(None)))
                    .into_any_element(),
                Button::new("sync-take-back", take_back)
                    .variant(ButtonVariant::Quiet)
                    .on_click(self.press(|me| me.answer_sync(Some((false, true)))))
                    .into_any_element(),
                Button::new("sync-keep", keep)
                    .on_click(self.press(|me| me.answer_sync(Some((false, false)))))
                    .into_any_element(),
            ])
            .into_any_element()
    }

    /// What it changed, in place of the page: each change, newest first, with its Undo or Put it back.
    fn changes(self: &Rc<Self>, sync: &ToolSyncModel, agents: &[ToolAgentView]) -> AnyElement {
        let t = &words().kit.setup.server_tiles;
        let changes: Vec<&ToolSyncChange> = sync.changes.iter().flatten().collect();
        let standing = changes.iter().filter(|one| !one.undone).count();
        let rows: Vec<SettingItem> = changes
            .into_iter()
            .map(|change| {
                let said = change_said(change, agents);
                let copied = change.kind == SyncKind::Copied;
                let id = (ElementId::from("change"), change.id.clone());
                let mut item = if change.undone {
                    let heard = format!("{}: {said}", t.undone);
                    SettingItem::new(
                        id,
                        Said::element(el(&STYLES, "struck").tag("span").text(said)),
                    )
                    .heard(heard)
                } else {
                    SettingItem::new(id, said)
                };
                item = item
                    .icon(if copied {
                        IconName::Copy
                    } else {
                        IconName::Remove
                    })
                    .detail(change.at.clone());
                if change.undone {
                    return item;
                }
                let undone = change.id.to_string();
                item.control(
                    Button::new(
                        (ElementId::from("change-undo"), change.id.clone()),
                        if copied { t.undo } else { t.put_back },
                    )
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .on_click(self.press(move |me| me.model.undo(&undone))),
                )
            })
            .collect();
        SettingDrill::new(
            "what-it-changed",
            t.changed,
            match self.kind {
                Tool::Server => words().app.settings.tool_item.servers.back,
                Tool::Skill => words().app.settings.tool_item.skills.back,
            },
            SettingItems::new("changes").label(t.changed).items(rows),
        )
        .aside(standing.to_string())
        .on_back(self.back())
        .takes_focus()
        .into_any_element()
    }

    /* ---- the skills ---- */

    fn skills(
        self: &Rc<Self>,
        tools: &AgentTools,
        agents: &[ToolAgentView],
        projects: &[ToolProjectView],
    ) -> Vec<AnyElement> {
        let Some(store) = self.skills.clone() else {
            return Vec::new();
        };
        let t = &words().app.settings.tool_item.skills;
        let all: Vec<SkillTileModel> = tools
            .skills
            .iter()
            .filter_map(|row| skill_tile(row, store.available(&row.name)))
            .collect();
        let open = self.inner.get().open.clone();
        let mut parts = Vec::new();
        let opened = all
            .iter()
            .find(|one| open == Some(Open::One(one.id.to_string())));
        if let Some(skill) = opened {
            parts.push(self.skill(skill.clone(), &store, agents, projects));
        } else {
            let sorted = |repository: Option<&SharedString>| {
                let mut list: Vec<&SkillTileModel> = all
                    .iter()
                    .filter(|one| one.repository.as_ref() == repository)
                    .collect();
                list.sort_by_key(|one| {
                    (one.failed.is_none(), !one.update, one.name.to_lowercase())
                });
                list.into_iter()
                    .map(|one| self.skill_item(one, agents, projects))
                    .collect::<Vec<_>>()
            };
            let yours = sorted(None);
            let adding = store.clone();
            let mut group = SettingGroup::new("skills", t.title).action(
                Button::new("skills-add", t.add)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .icon(IconName::Plus)
                    .on_click(move |_, _, _| adding.start_adding()),
            );
            group = if yours.is_empty() {
                group.child(self.none(agents))
            } else {
                group.child(SettingItems::new("skills-list").label(t.title).items(yours))
            };
            parts.push(
                group
                    .children(self.same_everywhere(&sync_of(&tools.skill_sync), agents))
                    .into_any_element(),
            );
            for repository in repositories(&all) {
                parts.push(self.repository(
                    &repository,
                    t.file_note,
                    projects,
                    sorted(Some(&repository)),
                ));
            }
        }
        if store.reviewing() {
            parts.push(review_dialog(&store));
        }
        let asked = self.inner.get().asking.clone();
        if let Some(skill) = all
            .iter()
            .find(|one| Some(one.id.as_ref()) == asked.as_deref())
        {
            let t = &words().kit.setup.skill_sheet;
            let shut = |me: &Rc<ToolsSection>| me.inner.update(|inner| inner.asking = None);
            let name = skill.name.to_string();
            parts.push(
                Dialog::new("remove-skill", t.remove_title(&name), self.act(shut))
                    .description(t.remove_what)
                    .actions([
                        Button::new("remove-cancel", t.cancel)
                            .variant(ButtonVariant::Quiet)
                            .on_click(self.press(shut))
                            .into_any_element(),
                        Button::new("remove-confirm", t.remove_confirm)
                            .variant(ButtonVariant::Danger)
                            .on_click(self.press(move |me| {
                                shut(me);
                                store.remove(&name);
                            }))
                            .into_any_element(),
                    ])
                    .into_any_element(),
            );
        }
        parts
    }

    fn skill_item(
        self: &Rc<Self>,
        skill: &SkillTileModel,
        agents: &[ToolAgentView],
        projects: &[ToolProjectView],
    ) -> SettingItem {
        let t = &words().kit.setup.skill_tiles;
        // It didn't load, an update waits, else who gets it where that differs and what it is.
        let drawn = SettingItem::new(
            (ElementId::from("skill"), skill.id.clone()),
            skill.name.clone(),
        )
        .icon(IconName::Knowledge);
        let drawn = match &skill.failed {
            Some(failed) if failed.loads == Some(true) => {
                waits(drawn, TileTone::Failed, t.front_ignored)
            }
            Some(_) => waits(drawn, TileTone::Failed, t.didnt_load),
            None if skill.update => waits(drawn, TileTone::Yours, t.update_ready),
            None => {
                let reach = match skill.roles.is_empty() {
                    true => String::new(),
                    false => reach_of(skill, projects, &words().kit.setup.tool_words),
                };
                let said: Vec<&str> = [reach.as_str(), skill.about.as_ref()]
                    .into_iter()
                    .filter(|one| !one.is_empty())
                    .collect();
                drawn.detail(said.join(" · "))
            }
        };
        self.item(
            Item {
                id: skill.id.clone(),
                name: skill.name.clone(),
                repository: skill.repository.clone(),
                on: !skill.roles.is_empty(),
                holders: holders_of(&skill.here, agents),
                removes: skill.from.is_some() && skill.repository.is_none(),
                drawn,
            },
            agents,
        )
    }

    fn skill(
        self: &Rc<Self>,
        skill: SkillTileModel,
        store: &Rc<SkillsModel>,
        agents: &[ToolAgentView],
        projects: &[ToolProjectView],
    ) -> AnyElement {
        let name = skill.name.to_string();
        let repository = skill.repository.clone();
        let (update, from) = (skill.update, skill.from.is_some());
        let (rolling, roles_name) = (self.clone(), name.clone());
        let (projecting, project_name) = (self.clone(), name.clone());
        let mut sheet = SkillSheet::new(
            "skill-open",
            skill,
            agents.to_vec(),
            projects.to_vec(),
            self.back(),
        )
        .heading_level(HeadingLevel::H2)
        .back(words().app.settings.tool_item.skills.back)
        .on_roles(move |roles, _, _| {
            let roles: Vec<&str> = roles.iter().map(|role| role.name()).collect();
            rolling
                .model
                .set_roles(Tool::Skill, &roles_name, repository.as_deref(), &roles);
        })
        .on_project(move |project, on, _, _| {
            projecting
                .model
                .set_in_project(Tool::Skill, &project_name, project, on);
        })
        .removing(store.busy());
        if update {
            let (reviewing, name) = (store.clone(), name.clone());
            sheet = sheet.on_update(move |_, _| reviewing.review_update(&name));
        }
        if from {
            let removing = store.clone();
            sheet = sheet.on_remove(self.act(move |me| {
                removing.remove(&name);
                me.open(None);
            }));
        }
        sheet.into_any_element()
    }
}

/// Finding a skill to add, then its card: a card open is reviewed, and added from it.
fn review_dialog(store: &Rc<SkillsModel>) -> AnyElement {
    let card: Option<SkillReviewModel> = store.card().and_then(|card| {
        let (update, replaces) = installs_over(&card);
        serde_json::from_value(json!({
            "id": card.id, "repo": card.source.repo, "ref": card.source.r#ref, "sha": card.source.sha,
            "subpath": card.source.subpath, "license": card.license, "description": card.description,
            "instructions": card.instructions, "files": card.files, "findings": card.findings,
            "installable": card.installable, "replaces": replaces, "update": update, "changes": card.changes,
        }))
        .ok()
    });
    let found: Option<SkillsFound> = store.found().and_then(|found| alike(&*found));
    let (closing, finding, reviewing) = (store.clone(), store.clone(), store.clone());
    let (installing, back) = (store.clone(), store.clone());
    AddSkillDialog::new("add-skill", move |_, _| closing.close())
        .found(found)
        .busy(store.busy())
        .error(store.error().map(Into::into))
        .card(card)
        .on_find(move |source, _, _| finding.find(&source))
        .on_review(move |subpath, _, _| reviewing.review(&subpath))
        .on_install(move |replace, _, _| installing.install(replace))
        .on_back(move |_, _| back.back())
        .into_any_element()
}

fn strings(all: &[SharedString]) -> Value {
    all.iter().map(|one| Value::from(one.to_string())).collect()
}

fn pairs(all: &std::collections::BTreeMap<SharedString, SharedString>) -> Value {
    Value::Object(
        all.iter()
            .map(|(key, value)| (key.to_string(), Value::from(value.to_string())))
            .collect(),
    )
}
