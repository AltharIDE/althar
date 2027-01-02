//! The page of Althar's settings (the renderer's `SettingsPage.tsx`): down the side, the quick settings' cards and every
//! section; beside them the section open, on a sheet of its own.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_contract::{Product, SignIn};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{IconName, mod_key};
use althar_kit::primitives::Provide;
use althar_kit_setup::{
    NavFocuses, SettingsGroup, SettingsLayout, SettingsNav, SettingsNavProps, SettingsNavText,
    SettingsSection,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, ScrollHandle,
    SharedString, Styled, Subscription, Task, Window, div,
};

use super::account_view::{AccountSection, OwnAccount};
use super::agent_catalog::AgentCatalogModel;
use super::agent_tools::{AgentToolsModel, Tool};
use super::agents_view::Agents;
use super::app_icon::AppIconModel;
use super::appearance_view::{app_icon, in_other_apps};
use super::changed_by::ChangedBy;
use super::changed_by_view::changed_by;
use super::choices::Choices;
use super::code_hosts_view::{OnWalk, code_hosts, walking};
use super::computers_view::{Around, ComputersSection, fewer_now};
use super::dictation_settings::DictationSettingsModel;
use super::dictation_view::dictation_section;
use super::differing::DifferingProjects;
use super::edge_place::EdgePlaceModel;
use super::presets::PresetsModel;
use super::presets_view::PresetsShown;
use super::quick_view::quick_cards;
use super::sections::{groups_for, section_title};
use super::sections_view as draws;
use super::storage::StorageModel;
use super::task_folder_place::TaskFolderPlaceModel;
use super::task_folders::TaskFoldersModel;
use super::task_folders_view::task_folders;
use super::tools_view::ToolsSection;
use crate::behind;
use crate::data::models::{Models, Watching};
use crate::features::accounts::removal::AccountRemoval;
use crate::features::accounts::sign_in::AccountSignIn;
use crate::features::connections::model::ConnectionsModel;
use crate::features::connections::walk::{Connect, Opens};
use crate::features::connections::ways::connections_of;
use crate::features::edge::model::EdgeModel;
use crate::features::edge::view::glance_of;
use crate::features::start::model::StartModel;
use crate::features::workspaces::behind_view::Behind;
use crate::features::workspaces::holds_view::{Holds, Part, Unshown, held};
use crate::features::workspaces::updating::{
    LAST_WITHOUT_HOME_SETTINGS, LAST_WITHOUT_INSTRUCTIONS, LAST_WITHOUT_PROJECT_SETTINGS,
    LAST_WITHOUT_SETTING_UP,
};
use crate::features::workspaces::window_workspace::Away;
use crate::host::{Hosted, ToolsHere};
use crate::model::moved;
use crate::model::{Scope, State};
use crate::navigation::tabs::{FIRST_SECTION, settings_section_of};
use crate::shared::code::open_in::{EditorKept, EditorList};
use crate::shared::code::view::editors_elsewhere;
use crate::shared::computers::places::PlacesModel;
use crate::shared::dictation::dictation;
use crate::shared::instructions::view::InstructionsSection;
use crate::shared::models::agents::can_pick;
use crate::shared::models::browser::Browsing;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::window::update::UpdateModel;
use crate::shared::words::workspace_name;
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::parts::part;
use crate::views::settling::in_a_moment;
use crate::views::{Goes, Going};

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

/// What the settings hold from one section to another, while their tab is open: a sign-in under way, what the person is
/// writing of their instructions, a choice still being kept.
pub struct SettingsState {
    workspace: Rc<Workspace>,
    host: Hosted,
    preferences: PreferencesModel,
    update: Rc<UpdateModel>,
    choices: Rc<Choices>,
    connections: Rc<ConnectionsModel>,
    start: Rc<StartModel>,
    accounts: Rc<AccountSignIn>,
    models: Models,
    _models: Watching,
    editors: Rc<EditorList>,
    presets: Rc<PresetsModel>,
    saved: Saved,
    instructions: Entity<InstructionsSection>,
    /// The workspace, by name, where the window is on another computer's.
    elsewhere: Option<Away>,
    /// This computer's own MCP servers and skills, where the workspace is another computer's.
    tools_here: Option<Rc<dyn ToolsHere>>,
    /// Add a worker was asked for from elsewhere in the window, until Computers opens it.
    adding: RefCell<bool>,
    /// Sent to the task folders to free space, from About: their row comes into view and lights as it opens.
    freeing: RefCell<bool>,
    /// The sign-in asked for from elsewhere in the window, until it starts.
    asked: RefCell<Option<AskedIn>>,
    /// The person's Althar account, in this computer's own window.
    account: Option<Rc<OwnAccount>>,
    /// The agent Agents opens on next: the one asked about.
    to_open: RefCell<Option<String>>,
    /// How far the page has scrolled, its sections one page.
    scroll: ScrollHandle,
    /// The side's focus, which goes on from one section's page to the next's.
    focuses: NavFocuses,
    _telling: Task<()>,
}

/// A sign-in asked for, and how many times the agents had been read then.
struct AskedIn {
    agent_id: String,
    account_id: Option<String>,
    at: u64,
}

impl SettingsState {
    /// Settings was gone to from elsewhere: its page opens at its top.
    pub fn at_top(&self) {
        self.scroll.set_offset(Default::default());
    }

    pub fn new(
        live: &Entity<Live>,
        host: Hosted,
        store: &Rc<PreferenceStore>,
        saved: Saved,
        elsewhere: Option<Away>,
        tools_here: Option<Rc<dyn ToolsHere>>,
        cx: &mut Context<SettingsState>,
    ) -> SettingsState {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let preferences = PreferencesModel::new(store, &scope);
        let update = UpdateModel::new(host.clone(), &scope);
        let writing = workspace.clone();
        let start = StartModel::new(workspace.clone(), &scope, true, false);
        let models = Models::of(&workspace);
        let told = scope.clone();
        let own = elsewhere.is_none();
        SettingsState {
            account: own.then(|| OwnAccount::new(workspace.clone(), &scope)),
            _models: models.watch(move || told.changed()),
            models,
            accounts: AccountSignIn::new(start.clone(), host.clone(), &scope),
            choices: Rc::new(Choices::new(workspace.clone(), &scope)),
            presets: PresetsModel::new(workspace.clone(), &scope),
            saved,
            connections: ConnectionsModel::new(workspace.clone(), &scope, true),
            start,
            editors: Rc::new(EditorList::new(
                workspace.clone(),
                editors_elsewhere(&workspace.id, cx),
                Rc::new(EditorKept(preferences.clone())),
                &scope,
            )),
            instructions: cx.new(|cx| InstructionsSection::new(writing, None, cx)),
            preferences,
            update,
            workspace,
            host,
            elsewhere,
            tools_here,
            adding: RefCell::default(),
            freeing: RefCell::default(),
            asked: RefCell::default(),
            to_open: RefCell::default(),
            scroll: ScrollHandle::new(),
            focuses: NavFocuses::default(),
            _telling,
        }
    }

    /// Asked to open an agent's page, where it is installed.
    pub fn open_agent(&self, agent_id: String) {
        *self.to_open.borrow_mut() = Some(agent_id);
    }

    /// Asked to sign an agent in again: its page opens with its sign-in started, the account's where one is named, once
    /// the agents are read again. A read already under way would take a sign-in in Terminal as done.
    pub fn sign_in(&self, agent_id: String, account_id: Option<String>) {
        *self.to_open.borrow_mut() = Some(agent_id.clone());
        *self.asked.borrow_mut() = Some(AskedIn {
            agent_id,
            account_id,
            at: self.start.checked(),
        });
        self.start.recheck();
    }

    /// Asked to sign in to Althar again, as the window's bar does: Your account starts it, once for each ask.
    pub fn sign_in_to_althar(&self, cx: &mut Context<SettingsState>) {
        if let Some(account) = &self.account {
            account.ask();
        }
        cx.notify();
    }

    /// The person's Althar account, while accounts are on.
    fn account(&self) -> Option<&Rc<OwnAccount>> {
        self.account.as_ref().filter(|_| self.host.accounts())
    }

    /// Starts the sign-in asked for, once the agents are read as they stand now.
    fn start_asked(&self) {
        let ready = self
            .asked
            .borrow()
            .as_ref()
            .is_some_and(|asked| self.start.checked() > asked.at);
        if !ready {
            return;
        }
        let Some(asked) = self.asked.take() else {
            return;
        };
        let Some(agent) = self.start.agent(&asked.agent_id) else {
            return;
        };
        if !agent.installed || agent.problem.is_some() {
            return;
        }
        // The account asked for, else the one signed out, else one a provider within it refused, else its first.
        let accounts = &agent.accounts;
        let account = accounts
            .iter()
            .find(|one| Some(&one.id) == asked.account_id.as_ref())
            .or_else(|| accounts.iter().find(|one| one.sign_in == SignIn::SignedOut))
            .or_else(|| {
                accounts.iter().find(|one| {
                    one.providers
                        .iter()
                        .flatten()
                        .any(|provider| provider.refused_at.is_some())
                })
            })
            .or(accounts.first());
        match account {
            Some(account) => self.accounts.again(&agent.id, &account.id),
            None => self.accounts.add(&agent.id),
        }
    }

    fn remote(&self) -> bool {
        self.workspace.id != HERE
    }

    fn name(&self) -> String {
        let away = self.elsewhere.as_ref().map(|away| away.name.as_str());
        workspace_name(self.remote(), away).name
    }

    /// Asked to add a worker: Computers opens it as it shows.
    pub fn add_worker(&self, cx: &mut Context<SettingsState>) {
        *self.adding.borrow_mut() = true;
        cx.notify();
    }

    /// A section where something waits on the person has a dot: an account to sign in again, a service signed out of.
    fn yours(&self, section: &str) -> bool {
        match section {
            "agents" => self.start.agents().is_some_and(|agents| {
                let off = self.models.agents_off();
                agents
                    .iter()
                    .filter(|agent| !off.contains(&agent.id))
                    .flat_map(|agent| &agent.accounts)
                    .any(|account| account.sign_in == SignIn::SignedOut)
            }),
            "code-hosts" => self.connections.list().is_some_and(|list| {
                connections_of(&list)
                    .iter()
                    .any(|connection| connection.needs_sign_in)
            }),
            _ => false,
        }
    }

    /// The person's name on the code host, for the commit co-author is shown on.
    fn author(&self) -> Option<String> {
        let list = self.connections.list()?;
        crate::features::connections::ways::connections_in(&list)
            .find(|connection| connection.product == Product::Github)
            .map(|connection| connection.account.login.clone())
    }
}

impl Drop for SettingsState {
    /// The settings' tab closes: a sign-in under way is left, as Cancel leaves it.
    fn drop(&mut self) {
        self.accounts.cancel();
    }
}

/// What a section keeps for itself: it goes with the section.
#[derive(Default)]
struct Own {
    /// The walk in to a service, open in place of the code hosts, under what it was opened from.
    walk: Option<(SharedString, Rc<Connect>)>,
    /// The agent open in Agents, in place of the page.
    opened: Option<String>,
    /// A test notification was sent from here, or the last couldn't be.
    sent: bool,
    untested: bool,
    /// The task folders' row is lit: the person was sent there to free space.
    lit: bool,
    /// Whether what every page kept is being cleared, or was.
    clearing: draws::Clearing,
}

/// How Althar looks outside its window: where it shows in other apps, what waits there now, and its icon.
struct Looks {
    edge: Rc<EdgePlaceModel>,
    home: RefCell<EdgeModel>,
    icon: Option<Rc<AppIconModel>>,
}

impl Looks {
    fn new(workspace: Rc<Workspace>, host: &Hosted, scope: &Scope) -> Looks {
        let mut home = EdgeModel::new(workspace, scope);
        home.follow(true);
        Looks {
            edge: EdgePlaceModel::new(host.clone(), scope),
            home: RefCell::new(home),
            icon: AppIconModel::new(host.clone(), scope),
        }
    }

    /// Asked where it shows again as it comes back, since a screen with a notch comes and goes.
    fn set_shown(&self, shown: bool) {
        self.home.borrow_mut().follow(shown);
        if shown {
            self.edge.look();
        }
    }
}

/// The settings, on a section.
pub struct SettingsScreen {
    /// Every model, behind the presets' pickers.
    browsing: Browsing,
    /// The page drawn again behind them, once no model has changed for a moment: since when ([`moved`]).
    behind: Option<(u64, Task<()>)>,
    section: String,
    state: Entity<SettingsState>,
    goes: Goes,
    scope: Scope,
    own: State<Own>,
    storage: Option<Rc<StorageModel>>,
    removal: Rc<AccountRemoval>,
    /// The person's Althar account, where that is the section, made as it is first drawn.
    account: OnceCell<Rc<AccountSection>>,
    /// The MCP servers, or the skills, where that is the section.
    tools: Option<Rc<ToolsSection>>,
    /// The workspace's computers, where that is the section.
    computers: Option<ComputersSection>,
    /// What agents changed of the section.
    changed: Rc<ChangedBy>,
    /// The projects whose own rules are another than the template's, where the section is Tasks.
    differing: Option<Rc<DifferingProjects>>,
    /// The agents the person connects themselves, where Agents is the section.
    catalog: Option<Rc<AgentCatalogModel>>,
    /// What of the person's own setup is loaded, once an agent is open.
    setup: RefCell<Option<Rc<AgentToolsModel>>>,
    /// Where Althar shows in other apps and its icon, where Appearance is the section.
    looks: Option<Looks>,
    /// Dictation's settings, where that is the section and the window can dictate.
    dictation: Option<Rc<DictationSettingsModel>>,
    /// Finished tasks' folders on this computer, where that is the section.
    folders: Option<Rc<TaskFoldersModel>>,
    /// How many agents may start now, beside how many the person lets.
    places: Option<PlacesModel>,
    /// Where new ones go, chosen beside them.
    place: Option<Rc<TaskFolderPlaceModel>>,
    /// The switch of a whole agent the runtime didn't take.
    not_turned: State<Option<(String, bool)>>,
    _hearing: Subscription,
    _telling: Task<()>,
}

/// A workspace's own settings, as it has them; where it doesn't take a change from this window yet, as they stand there,
/// under one strip that offers its update (`WorkspaceSettings.tsx`).
pub(super) fn held_settings(
    holds: &Holds,
    id: &'static str,
    parts: Vec<AnyElement>,
) -> Vec<AnyElement> {
    if holds.can("SetPlansAndReviews") {
        return parts;
    }
    let line = behind!(settings, holds.name(), LAST_WITHOUT_HOME_SETTINGS);
    vec![
        el(&STYLES, "heldPage")
            .element(holds.update(line))
            .element(held(id, parts))
            .into_any_element(),
    ]
}

impl SettingsScreen {
    pub fn new(
        section: &str,
        state: Entity<SettingsState>,
        goes: Goes,
        cx: &mut Context<SettingsScreen>,
    ) -> SettingsScreen {
        let section = settings_section_of(section)
            .unwrap_or(FIRST_SECTION)
            .to_owned();
        let (workspace, host, remote, start, signing, elsewhere) = {
            let state = state.read(cx);
            (
                state.workspace.clone(),
                state.host.clone(),
                state.remote(),
                state.start.clone(),
                state.accounts.signing_in(),
                state.remote().then(|| state.name()),
            )
        };
        let (scope, _telling) = scope(&workspace, cx);
        // Agents opens on its page, but while one is signing in: on that one.
        let opened = signing.map(|flow| flow.agent_id);
        // This computer's storage is measured by its own runtime, which another workspace's window doesn't reach.
        let storage = (section == "about" && !remote)
            .then(|| Rc::new(StorageModel::new(workspace, host, &scope)));
        let folders = (section == "this-mac" && !remote)
            .then(|| TaskFoldersModel::new(state.read(cx).workspace.clone(), &scope));
        let looks = (section == "appearance").then(|| {
            let state = state.read(cx);
            Looks::new(state.workspace.clone(), &state.host, &scope)
        });
        let dictation = (section == "this-mac")
            .then(|| dictation(cx))
            .flatten()
            .map(|host| DictationSettingsModel::new(host, state.read(cx).saved.clone(), &scope));
        let places = (section == "this-mac" && !remote).then(|| {
            let places = PlacesModel::new(state.read(cx).workspace.clone(), &scope);
            places.set_shown(true);
            places
        });
        let place = (section == "this-mac" && !remote)
            .then(|| TaskFolderPlaceModel::new(&state.read(cx).host, &scope))
            .flatten();
        let computers = (section == "computers").then(|| {
            let state = state.read(cx);
            ComputersSection::new(
                state.workspace.clone(),
                state.elsewhere.clone(),
                state.host.clone(),
                &goes,
                &scope,
                cx,
            )
        });
        let settings = state.read(cx).workspace.clone();
        let changed = ChangedBy::new(&settings, None, &scope);
        let differing =
            (section == "tasks").then(|| Rc::new(DifferingProjects::new(settings, &scope)));
        let browsing = {
            let state = state.read(cx);
            Browsing::new(&state.workspace, &state.saved, &scope)
        };
        SettingsScreen {
            browsing,
            behind: None,
            account: OnceCell::new(),
            computers,
            changed: Rc::new(changed),
            differing,
            catalog: (section == "agents")
                .then(|| AgentCatalogModel::new(start.clone(), &scope))
                .flatten(),
            setup: RefCell::default(),
            looks,
            dictation,
            places,
            folders,
            place,
            _hearing: cx.observe(&state, |_, _, cx| cx.notify()),
            own: State::new(
                Own {
                    opened,
                    ..Own::default()
                },
                &scope,
            ),
            tools: match section.as_str() {
                "mcp-servers" => Some(Tool::Server),
                "skills" => Some(Tool::Skill),
                _ => None,
            }
            .map(|kind| {
                let tools_here = state.read(cx).tools_here.clone();
                ToolsSection::new(kind, start.clone(), elsewhere, tools_here, &scope)
            }),
            removal: AccountRemoval::new(start, &scope),
            not_turned: State::new(None, &scope),
            section,
            state,
            goes,
            scope,
            storage,
            _telling,
        }
    }

    pub fn section(&self) -> &str {
        &self.section
    }

    /// The section drawn: Your account's address opens the first section where there is none, elsewhere or while accounts
    /// are off.
    fn drawn<'a>(&'a self, state: &SettingsState) -> &'a str {
        match self.section.as_str() {
            "account" if state.account().is_none() => FIRST_SECTION,
            section => section,
        }
    }

    /// Opens a computer out in Computers, as its address says: the workspace, or a worker by its id; none for all.
    pub fn set_computer(&mut self, id: Option<String>, cx: &mut Context<SettingsScreen>) {
        if let Some(computers) = &self.computers {
            computers.open(id);
            cx.notify();
        }
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<SettingsScreen>) {
        if let Some(computers) = &self.computers {
            computers.set_shown(shown);
        }
        if let Some(folders) = &self.folders {
            folders.set_shown(shown);
        }
        self.changed.set_shown(shown);
        if let Some(dictation) = &self.dictation {
            dictation.set_shown(shown);
        }
        if let Some(places) = &self.places {
            places.set_shown(shown);
        }
        if let Some(looks) = &self.looks {
            looks.set_shown(shown);
        }
        if let Some(catalog) = &self.catalog {
            catalog.set_shown(shown);
        }
        if let Some(differing) = &self.differing {
            differing.set_shown(shown);
        }
        if !shown {
            self.own.quietly(|own| own.lit = false);
        }
        if self.section == "instructions" {
            let instructions = self.state.read(cx).instructions.clone();
            instructions.read(cx).set_shown(shown);
        }
        if self.section == "tasks" {
            self.state.read(cx).presets.set_shown(shown);
        }
    }

    pub fn ready(&self) -> bool {
        true
    }

    /// The window came back to the front, as from a service's page a token was made on.
    pub fn came_forward(&self, cx: &App) {
        self.state.read(cx).start.recheck();
        if let Some(account) = self.account.get() {
            account.came_forward();
        }
        let walk = self.own.read(|own| own.walk.clone());
        if let Some((_, walk)) = walk {
            walk.came_forward();
        }
        // A drive taken out or put back shows.
        if let Some(place) = &self.place {
            place.read();
        }
        if let Some(dictation) = &self.dictation {
            dictation.read();
        }
    }

    /// What of the person's own setup is loaded, read as an agent opens, where the workspace reads their agents' tools.
    fn setup(&self, state: &SettingsState) -> Option<Rc<AgentToolsModel>> {
        let opened = self.own.read(|own| own.opened.is_some());
        let reads = opened && state.workspace.calls().can_call("GetAgentTools");
        reads.then(|| {
            (self.setup.borrow_mut())
                .get_or_insert_with(|| {
                    AgentToolsModel::new(state.workspace.clone(), false, &self.scope)
                })
                .clone()
        })
    }

    /// The section, as another computer's workspace lets this window have it: its own settings as they stand there where
    /// it takes no change from here, and its update in place of what an older one can't do yet.
    fn held(&self, holds: &Holds, editors: &EditorList, parts: Vec<AnyElement>) -> Vec<AnyElement> {
        let name = holds.name();
        let older = |tag: &str, line: Behind| (!holds.can(tag)).then(|| vec![holds.update(line)]);
        match self.section.as_str() {
            "agents" if !holds.can("StartAccountSignIn") => {
                let mut held = vec![holds.update(behind!(agents, name, LAST_WITHOUT_SETTING_UP))];
                held.extend(parts);
                held
            }
            "mcp-servers" => older(
                "GetAgentTools",
                behind!(servers, name, LAST_WITHOUT_HOME_SETTINGS),
            )
            .unwrap_or(parts),
            "skills" => older(
                "ListSkills",
                behind!(skills, name, LAST_WITHOUT_HOME_SETTINGS),
            )
            .unwrap_or(parts),
            "code-hosts" => older(
                "ConnectToken",
                behind!(hosts, name, LAST_WITHOUT_SETTING_UP),
            )
            .unwrap_or(parts),
            "tasks" | "pull-requests" => held_settings(holds, "held-settings", parts),
            "instructions" => {
                let t = &words().app.settings.instructions_elsewhere;
                let part = Part {
                    id: "held-instructions",
                    reads: &["GetInstructions"],
                    changes: &["SetInstructions"],
                    unshown: Unshown {
                        icon: IconName::Pencil,
                        title: t.title(name),
                        line: t.line(&words().app.connections.workspace_holds.far("them")),
                    },
                    behind: behind!(instructions, name, LAST_WITHOUT_INSTRUCTIONS),
                };
                holds.part(part, || parts)
            }
            // The browser is this computer's; its editor needs the workspace to place a task's files here.
            "editor-and-browser" if !holds.can("PlaceInTask") => {
                let mut held =
                    vec![holds.update(behind!(editor, name, LAST_WITHOUT_PROJECT_SETTINGS))];
                held.extend(parts.into_iter().skip(usize::from(!editors.loading())));
                held
            }
            _ => parts,
        }
    }

    /// Down the side: the cards, what couldn't be kept of them, and the sections.
    fn side(&self, cx: &App) -> El {
        let state = self.state.read(cx);
        let model = &state.preferences;
        let goes = self.goes.clone();
        let cards = quick_cards(
            model,
            &state.host,
            true,
            Rc::new(move |section, cx| {
                goes.tell(Going::OpenSettings(Some(section.to_owned())), cx);
            }),
        );
        let item = |section: &&'static str| SettingsSection {
            id: (*section).into(),
            title: section_title(section).into(),
            icon: icon_of(section),
            yours: state.yours(section),
        };
        let groups = groups_for(state.remote(), &state.name())
            .into_iter()
            .map(|group| {
                let sections = group.sections.iter().map(item).collect();
                match group.title {
                    None => SettingsGroup::Plain(sections),
                    Some(title) => SettingsGroup::Headed {
                        title: title.into(),
                        note: None,
                        sections,
                    },
                }
            })
            .collect();
        let goes = self.goes.clone();
        let t = &words().app.settings.setting;
        // The column's own gap (`.side`), which reaches what it holds through no element of its own on the web.
        let mut side = El::new().style("display", "grid").style("gap", "20px");
        // Who the person is, on top.
        let open = self.goes.clone();
        let card = state.account().and_then(|account| {
            account.card(self.section == "account", move |_, cx| {
                open.tell(Going::OpenSettings(Some("account".to_owned())), cx);
            })
        });
        let focuses = || Rc::new(state.focuses.clone());
        if let Some(mut card) = card {
            card.focus = Some(state.focuses.of(&"account".into(), cx));
            side = side.element(Provide::new(focuses(), card));
        }
        side = side.element(Provide::new(focuses(), cards));
        if let Some(said) = draws::failed("cards-failed", model.failed(), t.failed) {
            side = side.element(said);
        }
        side.element(
            SettingsNav::new(
                "settings-nav",
                SettingsNavProps {
                    label: t.settings.into(),
                    groups,
                    value: self.drawn(state).to_owned().into(),
                    action: None,
                    text: SettingsNavText::default(),
                },
            )
            .focuses(state.focuses.clone())
            .on_change(move |section, _, cx| {
                goes.tell(Going::OpenSettings(Some(section.to_string())), cx);
            }),
        )
    }

    /// Opens a walk in to a service, in place of the code hosts.
    fn on_walk(&self, cx: &App) -> OnWalk {
        let state = self.state.read(cx);
        let (workspace, host) = (state.workspace.clone(), state.host.clone());
        let (scope, own) = (self.scope.clone(), self.own.clone());
        Rc::new(move |connecting, title, _, _| {
            let opens = Opens {
                service: connecting.service,
                again: connecting.again,
                server: connecting.server,
            };
            let ends = own.downgrade();
            let walk = Connect::new(workspace.clone(), host.clone(), opens, &scope, move || {
                if let Some(own) = ends.upgrade() {
                    leave(&own);
                }
            });
            own.update(|own| own.walk = Some((title, walk)));
        })
    }

    /// The section open.
    fn body(&self, cx: &mut Context<SettingsScreen>) -> Vec<AnyElement> {
        if let Some(computers) = &self.computers {
            let state = self.state.read(cx);
            let (choices, start) = (state.choices.clone(), state.start.clone());
            let around = Around {
                choices: &choices,
                start: &start,
                goes: &self.goes,
            };
            if state.adding.take() {
                computers.add_worker();
            }
            return computers.draw(&around, cx);
        }
        let state = self.state.read(cx);
        let model = &state.preferences;
        match self.drawn(state) {
            "account" => {
                let Some(own) = state.account() else {
                    return Vec::new();
                };
                let section = self.account.get_or_init(|| {
                    AccountSection::new(state.workspace.clone(), state.host.clone(), &self.scope)
                });
                section.draw(own, || state.at_top())
            }
            "agents" => {
                let own = self.own.clone();
                Agents {
                    start: &state.start,
                    accounts: &state.accounts,
                    removal: &self.removal,
                    models: &state.models,
                    not_turned: &self.not_turned,
                    host: &state.host,
                    place: state.name(),
                    setup: self.setup(state),
                    catalog: self.catalog.as_ref(),
                    opened: self.own.read(|own| own.opened.clone()),
                    on_open: Rc::new(move |agent| own.update(|own| own.opened = agent)),
                }
                .draw()
            }
            "instructions" => vec![state.instructions.clone().into_any_element()],
            "code-hosts" => {
                let walk = self.own.read(|own| own.walk.clone());
                match walk {
                    Some((title, walk)) => {
                        let own = self.own.clone();
                        vec![walking(title, &walk, &state.name(), move |_, _| {
                            leave(&own);
                        })]
                    }
                    None => code_hosts(&state.connections, &self.on_walk(cx)),
                }
            }
            "tasks" => {
                let mut parts = draws::tasks(
                    &state.choices,
                    self.differing.as_ref(),
                    state.remote(),
                    &mod_key("Enter"),
                );
                let agents: Vec<_> = (state.start.agents().into_iter().flatten())
                    .filter(can_pick)
                    .collect();
                let models = state.models.known();
                let presets = PresetsShown {
                    model: &state.presets,
                    agents: &agents,
                    models: models.as_deref().map_or(&[], Vec::as_slice),
                    saved: &state.saved,
                    browsing: &self.browsing,
                };
                parts.extend(presets.draw());
                parts
            }
            "pull-requests" => draws::pull_requests(&state.choices, state.author()),
            "this-mac" => {
                if state.freeing.take() {
                    self.own.quietly(|own| own.lit = true);
                }
                let lit = self.own.read(|own| own.lit);
                let folders = (self.folders.as_ref())
                    .and_then(|model| task_folders(model, lit, &self.goes, &state.workspace));
                let mut parts = draws::this_mac(
                    model,
                    &state.choices,
                    &state.host,
                    state.remote(),
                    &state.name(),
                    draws::OnThisComputer {
                        fewer: self.places.as_ref().and_then(fewer_now),
                        place: self.place.as_ref(),
                        folders,
                    },
                );
                parts.push(dictation_section(
                    self.dictation.as_ref(),
                    state.host.platform(),
                ));
                parts
            }
            "notifications" => {
                let (own, host) = (self.own.clone(), state.host.clone());
                let (sent, untested) = self.own.read(|own| (own.sent, own.untested));
                draws::notifications(model, &state.host, sent, untested, move |_, _| {
                    let went = host.test_notification();
                    own.update(|own| (own.sent, own.untested) = (went, !went));
                })
            }
            "appearance" => {
                let mut parts = draws::appearance(model, &state.host);
                if let Some(looks) = &self.looks {
                    let mut home = looks.home.borrow_mut();
                    home.refresh();
                    let glance = home.home().is_some().then(|| glance_of(&home).edge);
                    parts.extend(in_other_apps(&looks.edge, glance));
                    parts.extend(looks.icon.as_ref().and_then(app_icon));
                }
                parts
            }
            "editor-and-browser" => {
                let (own, host) = (self.own.clone(), state.host.clone());
                let clearing = self.own.read(|own| own.clearing);
                draws::editor_and_browser(
                    model,
                    &state.editors,
                    state.remote().then(|| state.name()).as_deref(),
                    |id| state.host.editor_picture(id),
                    clearing,
                    move |_, cx| {
                        let Some(cleared) = host.clear_pages() else {
                            return;
                        };
                        own.update(|own| own.clearing = draws::Clearing::Clearing);
                        let own = own.clone();
                        cx.spawn(async move |_| {
                            let now = match cleared.await {
                                true => draws::Clearing::Cleared,
                                false => draws::Clearing::No,
                            };
                            own.update(|own| own.clearing = now);
                        })
                        .detach();
                    },
                )
            }
            "about" => {
                let (goes, frees) = (self.goes.clone(), self.state.clone());
                draws::about(
                    model,
                    &state.update,
                    &self.goes,
                    &state.host,
                    self.storage.as_ref(),
                    move |_, cx| {
                        *frees.read(cx).freeing.borrow_mut() = true;
                        goes.tell(Going::OpenSettings(Some("this-mac".into())), cx);
                    },
                )
            }
            "mcp-servers" | "skills" => self
                .tools
                .as_ref()
                .map(ToolsSection::draw)
                .unwrap_or_default(),
            // Every section the settings list is above (`sections`).
            _ => Vec::new(),
        }
    }
}

/// Leaves the walk in open for the list, stopping what it left under way.
fn leave(own: &State<Own>) {
    let walk = own.update(|own| own.walk.take());
    if let Some((_, walk)) = walk {
        walk.close();
    }
}

fn icon_of(section: &str) -> IconName {
    match section {
        "account" => IconName::Session,
        "agents" => IconName::Agents,
        "mcp-servers" => IconName::Plug,
        "skills" => IconName::Knowledge,
        "instructions" => IconName::Pencil,
        "code-hosts" => IconName::Branch,
        "tasks" => IconName::Work,
        "pull-requests" => IconName::Pr,
        "computers" => IconName::Worker,
        "this-mac" => IconName::Load,
        "notifications" => IconName::Bell,
        "appearance" => IconName::Image,
        "editor-and-browser" => IconName::File,
        _ => IconName::Down,
    }
}

impl Drop for SettingsScreen {
    fn drop(&mut self) {
        leave(&self.own);
    }
}

impl SettingsScreen {
    /// The page: its side, and the section open.
    fn page(&mut self, cx: &mut Context<SettingsScreen>) -> SettingsLayout {
        let side = self.side(cx);
        // As the page's `.body` sets its sections apart.
        let state = self.state.read(cx);
        state.accounts.look();
        state.start_asked();
        let section = self.drawn(state).to_owned();
        if section == "agents"
            && let Some(agent) = state.to_open.take()
        {
            self.own.update(|own| own.opened = Some(agent));
        }
        let banner = state.account().and_then(|account| account.banner());
        let changed = changed_by(&self.changed, &format!("althar/{section}"));
        let (holds, editors) = {
            let state = self.state.read(cx);
            let holds = Holds::of(&state.workspace, state.name());
            (holds, state.editors.clone())
        };
        let parts = self.body(cx);
        let body = (changed
            .into_iter()
            .chain(self.held(&holds, &editors, parts)))
        .fold(
            El::new().style("display", "grid").style("gap", "30px"),
            El::element,
        );
        let title = section_title(&section);
        let scroll = self.state.read(cx).scroll.clone();
        let mut layout = SettingsLayout::new("settings", section, title, side, body).scroll(scroll);
        if let Some(banner) = banner {
            layout = layout.banner(banner);
        }
        layout
    }
}

impl Render for SettingsScreen {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsScreen>,
    ) -> impl IntoElement {
        // The models open over the page are drawn apart from it. Behind them the page stays as it is until the person's
        // hand rests: a model switched off is off in the dialog at once, and in the page behind it a moment after.
        let open = self.browsing.is_open();
        let as_of = open.then(moved);
        if self.behind.as_ref().map(|(at, _)| *at) != as_of {
            self.behind = as_of.map(|at| (at, in_a_moment(window, cx)));
        }
        let page = part("page", cx, |this, _, cx| this.page(cx)).stays(open);
        let models = part("models", cx, |this, _, _| {
            div().children(this.browsing.over("settings-models"))
        });
        div()
            .size_full()
            .child(page)
            .children(open.then_some(models))
    }
}
