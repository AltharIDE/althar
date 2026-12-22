//! The page of Althar's settings (the renderer's `SettingsPage.tsx`): down the side, the quick settings' cards and every
//! section; beside them the section open, on a sheet of its own.

use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_contract::{Product, SignIn};
use althar_kit::css::El;
use althar_kit::foundations::{Icon, IconName, mod_key};
use althar_kit_setup::control_center::{ControlGrid, ControlPlace, ControlToggle};
use althar_kit_setup::{
    SettingsGroup, SettingsLayout, SettingsNav, SettingsNavProps, SettingsNavText, SettingsSection,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext, Context, ElementId, Entity, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Task, Window, div,
};

use super::agent_tools::Tool;
use super::agents_view::Agents;
use super::cards::{Quick, cards_of, turn};
use super::choices::Choices;
use super::code_hosts_view::{OnWalk, code_hosts, walking};
use super::sections::{groups_for, section_title};
use super::sections_view as draws;
use super::storage::StorageModel;
use super::tools_view::ToolsSection;
use crate::data::models::{Models, Watching};
use crate::features::accounts::removal::AccountRemoval;
use crate::features::accounts::sign_in::AccountSignIn;
use crate::features::connections::model::ConnectionsModel;
use crate::features::connections::walk::{Connect, Opens};
use crate::features::connections::ways::connections_of;
use crate::features::start::model::StartModel;
use crate::host::Hosted;
use crate::model::{Scope, State};
use crate::navigation::tabs::{FIRST_SECTION, settings_section_of};
use crate::shared::code::open_in::{EditorChoice, EditorList};
use crate::shared::instructions::view::InstructionsSection;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::window::update::UpdateModel;
use crate::shared::words::workspace_name;
use crate::views::live::{Live, scope};
use crate::views::{Goes, Going};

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
    instructions: Entity<InstructionsSection>,
    /// The workspace, by name, where the window is on another computer's.
    elsewhere: Option<String>,
    _telling: Task<()>,
}

/// The editor files open in, as the preferences keep it.
struct EditorKept(PreferencesModel);

impl EditorChoice for EditorKept {
    fn editor(&self) -> Option<String> {
        self.0.now().editor
    }

    fn set_editor(&self, editor: &str) {
        self.0.set("editor", editor);
    }
}

impl SettingsState {
    pub fn new(
        live: &Entity<Live>,
        host: Hosted,
        store: &Rc<PreferenceStore>,
        elsewhere: Option<String>,
        cx: &mut Context<SettingsState>,
    ) -> SettingsState {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let preferences = PreferencesModel::new(store, &scope);
        let update = UpdateModel::new(host.clone(), &scope);
        let writing = workspace.clone();
        let start = StartModel::new(workspace.clone(), &scope, true, false);
        let models = Models::new(&workspace);
        let told = scope.clone();
        SettingsState {
            _models: models.watch(move || told.changed()),
            models,
            accounts: AccountSignIn::new(start.clone(), host.clone(), &scope),
            choices: Rc::new(Choices::new(workspace.clone(), &scope)),
            connections: ConnectionsModel::new(workspace.clone(), &scope, true),
            start,
            editors: Rc::new(EditorList::new(
                workspace.clone(),
                None,
                Rc::new(EditorKept(preferences.clone())),
                &scope,
            )),
            instructions: cx.new(|cx| InstructionsSection::new(writing, None, cx)),
            preferences,
            update,
            workspace,
            host,
            elsewhere,
            _telling,
        }
    }

    fn remote(&self) -> bool {
        self.workspace.id != HERE
    }

    fn name(&self) -> String {
        workspace_name(self.remote(), self.elsewhere.as_deref()).name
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
}

/// A card's name was pressed: the section it is in.
pub type OnSection = Rc<dyn Fn(&'static str, &mut App)>;

/// What is changed most often, as round switches (`QuickCards.tsx`): two to a row, or one under another down the side of the
/// Settings tab.
pub fn round_cards(
    model: &PreferencesModel,
    host: &Hosted,
    side: bool,
    on_section: OnSection,
) -> ControlGrid {
    let mut cards = ControlGrid::new()
        .row(28.)
        .columns(if side { 2 } else { 4 });
    for (i, card) in (0u32..).zip(cards_of(&model.now())) {
        let row = 1 + if side { i } else { i / 2 } * 2;
        let (turning, host) = (model.clone(), host.clone());
        let (opens, section) = (on_section.clone(), card.section);
        let quick = card.quick;
        let place = if side { "card" } else { "quick-card" };
        cards = cards.child(
            ControlToggle::new(
                (ElementId::from(place), card.key),
                card.title,
                card.on,
                Icon::new(match quick {
                    Quick::Awake => IconName::Cup,
                    Quick::Notify => IconName::Bell,
                    Quick::Sound => IconName::Sound,
                    Quick::Load => IconName::Load,
                })
                .size(16.),
            )
            .opens_name(format!("{} {}", card.title, card.line))
            .line(SharedString::from(card.line))
            .place(Some(ControlPlace {
                column: if side || i % 2 == 0 { (1, 3) } else { (3, 5) },
                row: Some((row, row + 2)),
            }))
            .on_change(move |on, _, _| {
                turn(&turning, quick, on, &host.sounds(), host.platform());
            })
            .on_open(move |_, _, cx| opens(section, cx)),
        );
    }
    cards
}

/// The settings, on a section.
pub struct SettingsScreen {
    section: String,
    state: Entity<SettingsState>,
    goes: Goes,
    scope: Scope,
    own: State<Own>,
    storage: Option<Rc<StorageModel>>,
    removal: Rc<AccountRemoval>,
    /// The MCP servers, or the skills, where that is the section.
    tools: Option<Rc<ToolsSection>>,
    /// The switch of a whole agent the runtime didn't take.
    not_turned: State<Option<(String, bool)>>,
    _hearing: Subscription,
    _telling: Task<()>,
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
        SettingsScreen {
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
            .map(|kind| ToolsSection::new(kind, start.clone(), elsewhere, &scope)),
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

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<SettingsScreen>) {
        if self.section == "instructions" {
            let instructions = self.state.read(cx).instructions.clone();
            instructions.read(cx).set_shown(shown);
        }
    }

    pub fn ready(&self) -> bool {
        true
    }

    /// The window came back to the front, as from a service's page a token was made on.
    pub fn came_forward(&self, cx: &App) {
        self.state.read(cx).start.recheck();
        let walk = self.own.read(|own| own.walk.clone());
        if let Some((_, walk)) = walk {
            walk.came_forward();
        }
    }

    /// Down the side: the cards, what couldn't be kept of them, and the sections.
    fn side(&self, cx: &App) -> El {
        let state = self.state.read(cx);
        let model = &state.preferences;
        let goes = self.goes.clone();
        let cards = round_cards(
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
        let mut side = El::new()
            .style("display", "grid")
            .style("gap", "20px")
            .element(cards);
        if let Some(said) = draws::failed("cards-failed", model.failed(), t.failed) {
            side = side.element(said);
        }
        side.element(
            SettingsNav::new(
                "settings-nav",
                SettingsNavProps {
                    label: t.settings.into(),
                    groups,
                    value: self.section.clone().into(),
                    action: None,
                    text: SettingsNavText::default(),
                },
            )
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
    fn body(&self, cx: &App) -> Vec<AnyElement> {
        let state = self.state.read(cx);
        let model = &state.preferences;
        match self.section.as_str() {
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
            "tasks" => draws::tasks(&state.choices, state.remote(), &mod_key("Enter")),
            "pull-requests" => draws::pull_requests(&state.choices, state.author()),
            "this-mac" => draws::this_mac(
                model,
                &state.choices,
                &state.host,
                state.remote(),
                &state.name(),
            ),
            "notifications" => {
                let (own, host) = (self.own.clone(), state.host.clone());
                let (sent, untested) = self.own.read(|own| (own.sent, own.untested));
                draws::notifications(model, &state.host, sent, untested, move |_, _| {
                    let went = host.test_notification();
                    own.update(|own| (own.sent, own.untested) = (went, !went));
                })
            }
            "appearance" => draws::appearance(model, &state.host),
            "editor-and-browser" => draws::editor_and_browser(model, &state.editors),
            "about" => {
                let goes = self.goes.clone();
                draws::about(
                    model,
                    &state.update,
                    &self.goes,
                    &state.host,
                    self.storage.as_ref(),
                    move |_, cx| {
                        goes.tell(Going::OpenSettings(Some("this-mac".into())), cx);
                    },
                )
            }
            "mcp-servers" | "skills" => self
                .tools
                .as_ref()
                .map(ToolsSection::draw)
                .unwrap_or_default(),
            // Not ported yet (this folder's `mod`).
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

impl Render for SettingsScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<SettingsScreen>) -> impl IntoElement {
        let side = self.side(cx);
        // As the page's `.body` sets its sections apart.
        self.state.read(cx).accounts.look();
        let body = self.body(cx).into_iter().fold(
            El::new().style("display", "grid").style("gap", "30px"),
            El::element,
        );
        div().size_full().child(SettingsLayout::new(
            "settings",
            self.section.clone(),
            section_title(&self.section),
            side,
            body,
        ))
    }
}
