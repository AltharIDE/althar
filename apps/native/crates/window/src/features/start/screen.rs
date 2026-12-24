//! The first screen (the renderer's `features/start/StartView.tsx`): on a first run, the kit's Welcome: a short tour of
//! what Althar does, then the agents on this computer, each with the one thing it needs; the first project, of the
//! repositories found where people keep code (`first_project`); what other tools left in its folders; where its code is,
//! for pull requests, and a tracker, for issues; and on the agents' step crash reports, asked once as a quiet line with its
//! switch. The project is made on its step, and the welcome stays on show until its last step opens it, or the person goes
//! elsewhere (`ended`).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_contract::{AgentStatus, PlanStep, ProjectSummary, SignIn};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{BrandMark, Icon, IconName, RuntimeState};
use althar_kit::primitives::{Align, Button, ButtonSize, Menu, MenuItem, Problem};
use althar_kit_screens::account_door::AccountDoor;
use althar_kit_screens::{Welcome, WelcomeBring, WelcomeError, WelcomeProps, WelcomeStep};
use althar_kit_setup::repository_pick::{RepositoryChoice, RepositoryPick, RepositoryPickProps};
use althar_kit_setup::{CrashReportsLine, OtherTools, PinnedDownload, RuntimeEntry, Said};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, Styled, Task, Window, div,
};

use super::first_project::FirstProject;
use super::model::StartModel;
use super::welcome;
use crate::features::accounts::sign_in::AccountSignIn;
use crate::features::accounts::view::agent_sign_in;
use crate::features::connections::flow_view::connecting_here;
use crate::features::connections::model::ConnectionsModel;
use crate::features::connections::view::{Drawn, connections};
use crate::features::connections::walk::{Connect, Opens};
use crate::features::connections::ways::{ServiceKind, host_connected, trackers_offered};
use crate::features::elsewhere::model::ElsewhereModel;
use crate::features::elsewhere::tiles_view::tile_of;
use crate::features::elsewhere::unsent::UnsentBringIns;
use crate::features::new_project::draft::Way;
use crate::features::new_project::model::NewProjectModel;
use crate::features::new_project::side_view::Side;
use crate::features::repositories::model::RepositoriesModel;
use crate::host::{Hosted, WelcomeMilestone};
use crate::model::{Scope, State};
use crate::navigation::Place;
use crate::shared::account::cloud_sign_in::CloudSignIn;
use crate::shared::account::view::{door_step, open_code_page};
use crate::shared::cards::put_on_host::{HostConnection, PutOnHost, host_choices};
use crate::shared::cards::put_on_host_view::put_on_host;
use crate::shared::models::agents::{brand_of, pinned_of};
use crate::shared::repositories::host_repositories::ready_hosts;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::words::{device, workspace_name};
use crate::state::Saved;
use crate::views::Goes;
use crate::views::brands::{model_mark, service_mark};
use crate::views::live::{Live, scope};

static STYLES: Module = Module::new("renderer/features/start/Start.module.css");

/// The longest the welcome waits, as its project is made, to know whether other tools left anything to bring in.
const LOOK_MOST: u64 = 4_000;

/// The walk in to a service open in a step's list, in its place: each step keeps its own.
type Walking = Rc<State<HashMap<ServiceKind, Rc<Connect>>>>;

/// The first screen, before there is any project.
pub struct StartScreen {
    model: Rc<StartModel>,
    accounts: Rc<AccountSignIn>,
    project: Rc<FirstProject>,
    /// The welcome's own draft, for a clone or a new repository: it goes with the welcome, so no tab is left behind.
    draft: Rc<NewProjectModel>,
    /// The way the project was made from: with it, the steps after.
    made_way: Option<Way>,
    connections: Rc<ConnectionsModel>,
    walking: Walking,
    elsewhere: Rc<ElsewhereModel>,
    host: Hosted,
    saved: Saved,
    goes: Goes,
    scope: Scope,
    workspace: Rc<Workspace>,
    /// Whether the tour was seen is read as the welcome opens: once over, it stays on the track, and Back goes to it.
    seen: bool,
    step: WelcomeStep,
    /// The step the usage data was last told of.
    said: Option<WelcomeStep>,
    made: Option<ProjectSummary>,
    /// The repositories of the project made, to say where its one is only on this computer.
    stays: Option<RepositoriesModel>,
    /// The form putting that repository on a host, while it is open.
    putting: Rc<State<Option<Rc<PutOnHost>>>>,
    /// The door before the welcome: the person's Althar account's, until it is passed on this computer.
    door: Option<Rc<CloudSignIn>>,
    /// Its last step opened the project, or it was left: the window shows its own screens again.
    ended: bool,
    /// It ended by its last step's Open.
    opened: bool,
    preferences: PreferencesModel,
    find: Rc<Cell<bool>>,
    _telling: Task<()>,
}

/// An agent's sign-in, as a row of the kit's list of agents (`runtimeEntry`). A row signed in says so, before its version:
/// someone new needn't know what a version number means to see it is ready.
pub fn runtime_entry(agent: &AgentStatus, failed: Option<String>) -> RuntimeEntry {
    let signed_in = words().app.projects.start_view.signed_in;
    let mut entry = RuntimeEntry {
        id: agent.id.clone().into(),
        name: agent.name.clone().into(),
        brand: brand_of(&agent.id).map(model_mark),
        version: None,
        guide: agent.guide.is_none().then_some(false),
        state: RuntimeState::Ready,
        account: None,
        waiting: None,
        resets: None,
        moves_to: None,
        download: None,
        pinned: None,
        failed: None,
        no_build: None,
        needs: None,
        why: None,
        detail: None,
    };
    // Couldn't be checked this time: it says so on its own row, and the others stand as they are.
    if let Some(problem) = &agent.problem {
        entry.state = RuntimeState::Unchecked;
        entry.guide = None;
        entry.why = Some(problem.clone().into());
        return entry;
    }
    if agent.id == "copilot-direct" && (!agent.installed || agent.sign_in == SignIn::Unknown) {
        entry.state = RuntimeState::SignedOut;
        return entry;
    }
    // Not on this computer: downloading, or the way to have it, where Althar can fetch it.
    if let Some(download) = agent.download.as_ref().filter(|one| one.installing) {
        entry.state = RuntimeState::Installing;
        entry.guide = None;
        entry.download = Some(download.size.clone().into());
        return entry;
    }
    if !agent.installed {
        entry.state = RuntimeState::Missing;
        entry.download = agent
            .download
            .as_ref()
            .map(|download| download.size.clone().into());
        entry.pinned = pinned_of(agent).map(|pinned| PinnedDownload {
            from: pinned.from.into(),
            version: pinned.version.into(),
        });
        entry.failed = failed.map(Into::into);
        entry.no_build = (agent.no_build == Some(true)).then_some(true);
        return entry;
    }
    if agent.sign_in == SignIn::SignedOut {
        entry.state = RuntimeState::SignedOut;
    } else {
        entry.account = Some(signed_in.into());
    }
    entry
}

impl StartScreen {
    pub fn new(
        live: Entity<Live>,
        host: Hosted,
        goes: Goes,
        saved: Saved,
        preferences: &Rc<PreferenceStore>,
        cx: &mut Context<StartScreen>,
    ) -> StartScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let seen = welcome::toured(&saved);
        // Off, a first run starts at the welcome, and the door isn't marked passed, so one with accounts on meets it.
        let door = (host.accounts() && !welcome::door_passed(&saved))
            .then(|| CloudSignIn::new(workspace.clone(), &scope, true));
        let model = StartModel::new(workspace.clone(), &scope, true, false);
        let putting = Rc::new(State::new(None, &scope));
        StartScreen {
            accounts: AccountSignIn::new(model.clone(), host.clone(), &scope),
            model,
            project: FirstProject::new(workspace.clone(), host.clone(), &scope),
            draft: NewProjectModel::new(workspace.clone(), host.clone(), None, &scope),
            made_way: None,
            connections: ConnectionsModel::new(workspace.clone(), &scope, true),
            walking: Rc::new(State::new(HashMap::new(), &scope)),
            workspace: workspace.clone(),
            elsewhere: Rc::new(ElsewhereModel::new(
                workspace,
                UnsentBringIns::new(saved.clone()),
                None,
                &scope,
            )),
            preferences: PreferencesModel::new(preferences, &scope),
            host,
            saved,
            goes,
            scope,
            seen,
            step: if seen {
                WelcomeStep::Agents
            } else {
                WelcomeStep::Projects
            },
            said: None,
            made: None,
            stays: None,
            putting,
            door,
            ended: false,
            opened: false,
            find: Rc::new(Cell::new(false)),
            _telling,
        }
    }

    /// The project was opened, by its last step or by going elsewhere once it was made: the window's own screens show.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Its last step's Open was pressed, which goes with it: Tab goes on into the project.
    pub fn opened(&self) -> bool {
        self.opened
    }

    /// The person went elsewhere: once the project is made, the welcome is over.
    pub fn left(&mut self, cx: &mut Context<StartScreen>) {
        if self.made.is_some() && !self.ended {
            self.ended = true;
            cx.notify();
        }
    }

    /// The window came back to the front, as from signing in in Terminal, or a service's page a token was made on: each
    /// account is asked again, and a walk in to a service looks at what was brought back.
    pub fn came_forward(&self) {
        self.model.recheck();
        let walks: Vec<_> = self.walking.get().values().cloned().collect();
        for walk in walks {
            walk.came_forward();
        }
        self.draft.came_forward();
    }

    pub fn step(&self) -> WelcomeStep {
        self.step
    }

    /// The way its code comes in: the one chosen; else a folder of this computer's, unless a code host is connected and
    /// there's nothing here to offer.
    fn way(&self) -> Way {
        let connected = || {
            self.connections
                .list()
                .is_some_and(|list| !ready_hosts(Some(&list)).is_empty())
        };
        self.made_way.or(self.draft.draft().way).unwrap_or_else(|| {
            match self.project.candidates() {
                Some(all) if all.is_empty() && connected() => Way::Clone,
                _ => Way::Folder,
            }
        })
    }

    /// The three ways in, as a new project's page has them, over the list of what this computer has.
    fn ways(&self, way: Way) -> El {
        let (picking, adding) = (self.project.clone(), self.project.clone());
        let pick = RepositoryPick::new("repositories")
            .props(RepositoryPickProps {
                repositories: self.repositories(),
                picked: self.project.picked().into_iter().map(Into::into).collect(),
                ..RepositoryPickProps::default()
            })
            .focus_when(self.find.clone())
            .on_pick(move |id, _, _| picking.toggle(id))
            .on_add(move |_, _| adding.add());
        let mut shown = self.draft.shown();
        shown.setup.way = way;
        Side {
            model: &self.draft,
            shown: &shown,
            over: false,
            on_open: Rc::new(|_, _, _| {}),
            first: Some(pick.into_any_element()),
            height: 232.,
        }
        .draw()
    }

    /// The repositories found and added, as the list has them; none while they are looked for.
    fn repositories(&self) -> Option<Vec<RepositoryChoice>> {
        let all = self.project.candidates()?.into_iter();
        Some(
            all.map(|one| RepositoryChoice {
                id: one.id.into(),
                name: one.name.into(),
                place: one.place.into(),
                facts: Some(one.facts.into()),
            })
            .collect(),
        )
    }

    /// The door before the welcome, on a first run: using Althar on this computer with no account, or signing in to the
    /// person's Althar account by a code the browser confirms. Either way the welcome goes on, and the door is passed for
    /// good on this computer; the account is in Settings from then on. Turned off at the door, the welcome goes on.
    fn door(&self, cx: &mut Context<StartScreen>) -> Option<AccountDoor> {
        let account = self.door.clone().filter(|_| self.host.accounts())?;
        let me = cx.entity().downgrade();
        let pass = move |cx: &mut App| {
            let _ = me.update(cx, |this, cx| {
                welcome::mark_door_passed(&this.saved);
                this.door = None;
                cx.notify();
            });
        };
        let (local, on) = (account.clone(), pass.clone());
        let (signs_in, opens, cancels) = (account.clone(), account.clone(), account.clone());
        let host = self.host.clone();
        Some(
            AccountDoor::new("door", door_step(account.step()))
                .on_local(move |_, cx| {
                    // A sign-in under way stops: this computer is used with no account.
                    local.cancel();
                    on(cx);
                })
                .on_sign_in(move |_, _| signs_in.sign_in())
                .on_open_page(move |_, _| open_code_page(&opens, &host))
                .on_cancel(move |_, _| cancels.cancel())
                .on_continue(move |_, cx| pass(cx)),
        )
    }

    fn make(&mut self, cx: &mut Context<StartScreen>) {
        let way = self.way();
        let making = match way {
            Way::Folder => self.project.make(),
            _ => self.draft.create_alone(),
        };
        let (elsewhere, scope) = (self.elsewhere.clone(), self.scope.clone());
        let host = self.host.clone();
        cx.spawn(async move |this, cx| {
            let made = making.await;
            let created = made.is_some();
            let source = match way {
                Way::Folder => "folder",
                Way::Clone => "clone",
                Way::New => "new",
            };
            host.welcome_usage(WelcomeMilestone::Project {
                way: source,
                created,
            });
            let Some(made) = made else { return };
            // Never long: a look that takes more than a moment leaves the step out rather than hold the welcome up.
            let looked = elsewhere.load(&made.id);
            futures_lite::future::or(
                async {
                    looked.await;
                },
                scope.sleep(LOOK_MOST),
            )
            .await;
            let _ = this.update(cx, |this, cx| {
                this.stays = Some(RepositoriesModel::new(
                    this.workspace.clone(),
                    this.host.clone(),
                    &made.id,
                    &this.scope,
                ));
                this.made = Some(made);
                this.made_way = Some(way);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open(&mut self, cx: &mut Context<StartScreen>) {
        let Some(made) = &self.made else { return };
        let place = Place::project(made.id.clone()).in_workspace(HERE);
        self.ended = true;
        self.opened = true;
        self.goes.go(place, cx);
        self.host.welcome_usage(WelcomeMilestone::Completed);
        cx.notify();
    }

    /// ⌘N chooses a folder, ⌘↵ makes the project, on its step, as the screen says; Ctrl off a Mac.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<StartScreen>) {
        if self.step != WelcomeStep::Project || self.made.is_some() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if !modifiers.secondary(cx) || modifiers.shift || modifiers.alt {
            return;
        }
        match event.keystroke.key.as_str() {
            "n" => self.project.add(),
            "enter" => self.make(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Each agent as a row of the kit's list, with its own sign-in under it while one is under way: one of its accounts
    /// signing in again is named, as in Settings.
    fn runtimes(&self, agents: &[AgentStatus]) -> Vec<RuntimeEntry> {
        let again = self.accounts.signing_in().and_then(|flow| flow.again);
        let home = workspace_name(false, None).name;
        agents
            .iter()
            .map(|agent| {
                let mut entry = runtime_entry(agent, self.model.install_failed(&agent.id));
                if agent.problem.is_none() && (agent.installed || agent.id == "copilot-direct") {
                    let account = agent
                        .accounts
                        .iter()
                        .find(|one| Some(&one.id) == again.as_ref())
                        .map(|one| one.name.clone());
                    let id = SharedString::from(format!("signing-{}", agent.id));
                    entry.detail = agent_sign_in(id, agent, &self.accounts, 1, account, &home)
                        .map(Said::element);
                }
                entry
            })
            .collect()
    }

    /// Signs an agent in by its first account, or a new one where it has none.
    fn sign_in(&self, agent_id: &str) {
        let account = self
            .model
            .agent(agent_id)
            .and_then(|agent| agent.accounts.into_iter().next());
        match account {
            Some(account) => self.accounts.again(agent_id, &account.id),
            None => self.accounts.add(agent_id),
        }
    }

    /// The agents' step's foot: crash reports, asked once.
    fn foot(&self) -> CrashReportsLine {
        let model = self.preferences.clone();
        CrashReportsLine::new("crash-reports", model.now().crash_reports)
            .do_not_track(self.host.do_not_track())
            .on_change(move |on, _, _| model.set("crashReports", on))
    }

    /// The code hosts, or the trackers, to connect one; or the walk in to the one being connected, in their place.
    fn services(&self, only: ServiceKind) -> El {
        let (id, back) = match only {
            ServiceKind::Hosts => (
                "welcome-hosts",
                words().app.connections.connections_view.back_to.hosts,
            ),
            ServiceKind::Trackers => (
                "welcome-trackers",
                words().app.connections.connections_view.back_to.trackers,
            ),
        };
        let walk = self.walking.get().get(&only).cloned();
        if let Some(walk) = walk {
            let walking = self.walking.clone();
            // The welcome is this computer's own: what connects a service is kept here.
            let home = workspace_name(false, None).name;
            return connecting_here(
                (ElementId::from(id), "walk"),
                &walk,
                &home,
                back,
                move |_, _| {
                    leave(&walking, only);
                },
            );
        }
        let (workspace, host) = (self.workspace.clone(), self.host.clone());
        let (scope, walking) = (self.scope.clone(), self.walking.clone());
        connections(
            id,
            &self.connections,
            Drawn::Only(only),
            Rc::new(move |connecting, _, _| {
                let opens = Opens {
                    service: connecting.service,
                    again: connecting.again,
                    server: connecting.server,
                };
                let ends = Rc::downgrade(&walking);
                let walk =
                    Connect::new(workspace.clone(), host.clone(), opens, &scope, move || {
                        if let Some(walking) = ends.upgrade() {
                            leave(&walking, only);
                        }
                    });
                walking.update(|walks| walks.insert(only, walk));
            }),
        )
    }

    /// The project's one repository, only on this computer: said so, with the way to put it on a host connected, as its
    /// settings have it (the renderer's `StaysHere`). The form stands in its place while it is open.
    fn stays_here(&self) -> Option<El> {
        let repositories = self.stays.as_ref()?.repositories()?;
        let [only] = repositories.as_slice() else {
            return None;
        };
        if only.host.is_some() {
            return None;
        }
        if let Some(form) = self.putting.get().clone() {
            return Some(put_on_host("welcome-put-on-host", &form));
        }
        let list = self.connections.list();
        let choices = host_choices(list.as_ref());
        if choices.ready.is_empty() {
            return None;
        }
        let t = words().app.projects.start_view;
        let mut menu = Menu::new(
            "welcome-push-to",
            Button::new("welcome-push-to-open", t.push_to)
                .size(ButtonSize::Small)
                .trailing_icon(IconName::ChevronD),
            t.put_on,
        )
        .align(Align::End);
        for one in choices.hosts.iter().filter(|one| one.connected) {
            let Some(connection) = choices.ready.iter().find(|ready| ready.id == one.id) else {
                continue;
            };
            let connection = HostConnection {
                id: connection.id.clone(),
                name: connection.name.clone(),
                product: connection.product,
                thing: one.thing.to_owned(),
            };
            let (workspace, scope) = (self.workspace.clone(), self.scope.clone());
            let (project, repository) = (self.made.as_ref()?.id.clone(), only.id.clone());
            let (name, branch) = (only.name.clone(), only.branch.clone());
            let putting = Rc::downgrade(&self.putting);
            menu = gpui_kit::ParentElement::child(
                menu,
                MenuItem::new(t.new_on(one.thing, &one.name))
                    .lead(BrandMark::new(service_mark(one.brand)).size(14.))
                    .on_select(move |_, _: &mut Window, _: &mut App| {
                        let ends = || {
                            let putting = putting.clone();
                            move || {
                                if let Some(putting) = putting.upgrade() {
                                    putting.update(|putting| *putting = None);
                                }
                            }
                        };
                        let form = PutOnHost::new(
                            workspace.clone(),
                            &scope,
                            &project,
                            &repository,
                            &name,
                            branch.as_deref().unwrap_or("main"),
                            connection.clone(),
                            ends(),
                            ends(),
                        );
                        if let Some(putting) = putting.upgrade() {
                            putting.update(|putting| *putting = Some(Rc::new(form)));
                        }
                    }),
            );
        }
        Some(
            el(&STYLES, "staysHere")
                .tag("p")
                .element(Icon::new(IconName::Folder).size(14.))
                .child(
                    el(&STYLES, "staysHereWords")
                        .tag("span")
                        .text(t.stays_here(&only.name, device().this)),
                )
                .element(menu),
        )
    }

    /// What other tools left in the project's folders, where they left anything.
    fn bring(&self) -> Option<WelcomeBring> {
        let made = self.made.as_ref()?;
        let tiles = self.elsewhere.tiles();
        if tiles.is_empty() {
            return None;
        }
        let (picking, bringing) = (self.elsewhere.clone(), self.elsewhere.clone());
        let (id, scope) = (made.id.clone(), self.scope.clone());
        Some(WelcomeBring {
            content: OtherTools::new(
                "left",
                tiles.into_iter().map(tile_of).collect(),
                self.elsewhere.picked().into_iter().map(SharedString::from),
            )
            .on_pick(move |keys, on, _, _| {
                let keys: Vec<&str> = keys.iter().map(|key| key.as_ref()).collect();
                picking.on_pick(&keys, on);
            })
            .into_any_element(),
            go: self.elsewhere.go().map(Into::into),
            // Brought in behind the welcome: it moves on at once, and the board shows each task as it comes.
            on_go: Rc::new(move |_, _| {
                let going = bringing.bring(&id, Vec::<PlanStep>::new());
                scope.detach(async move {
                    going.await;
                });
            }),
        })
    }

    /// What went wrong with an account, with a way past one whose sign-out didn't work.
    fn unremoved(&self) -> Option<AnyElement> {
        self.model.unremoved()?;
        let error = self.model.error()?;
        let removing = self.model.clone();
        Some(
            el(&STYLES, "failure")
                .element(Problem::new("start-error", error))
                .element(
                    Button::new(
                        "remove-anyway",
                        words().app.projects.start_view.remove_anyway,
                    )
                    .size(ButtonSize::Small)
                    .on_click(move |_, _, _| removing.remove_anyway()),
                )
                .into_any_element(),
        )
    }
}

/// Leaves a step's walk in for its list, stopping what it left under way.
fn leave(walking: &Walking, only: ServiceKind) {
    // Taken out before it closes, as closing it says it changed.
    let walk = walking.update(|walks| walks.remove(&only));
    if let Some(walk) = walk {
        walk.close();
    }
}

impl Drop for StartScreen {
    /// Closing the screen leaves a sign-in under way, as Cancel does, and any walk in to a service.
    fn drop(&mut self) {
        self.accounts.cancel();
        self.draft.close();
        leave(&self.walking, ServiceKind::Hosts);
        leave(&self.walking, ServiceKind::Trackers);
    }
}

impl Render for StartScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<StartScreen>) -> impl IntoElement {
        if let Some(door) = self.door(cx) {
            return div().id("start").size_full().flex().flex_col().child(door);
        }
        if self.said != Some(self.step) {
            self.said = Some(self.step);
            self.host
                .welcome_usage(WelcomeMilestone::Step(self.step.as_str()));
        }
        let me = cx.entity().downgrade();
        self.accounts.look();
        let agents = self.model.agents();
        let error = self.model.error();
        // Still asking until the runtime answers, or says it can't.
        let runtimes = match (agents, &error) {
            (None, None) => None,
            (agents, _) => Some(self.runtimes(&agents.unwrap_or_default())),
        };
        let list = self.connections.list();
        let (way, draft) = (self.way(), self.draft.draft());
        let on_folders = way == Way::Folder;
        let props = WelcomeProps {
            toured: self.seen,
            runtimes,
            repositories: self.repositories(),
            picked: match way {
                Way::Folder => self.project.picked().into_iter().map(Into::into).collect(),
                Way::Clone => draft
                    .clones
                    .iter()
                    .map(|clone| clone.id.clone().into())
                    .collect(),
                Way::New if draft.fresh.is_some() || draft.brought(Way::New).next().is_some() => {
                    vec!["fresh".into()]
                }
                Way::New => Vec::new(),
            },
            // A new repository is named after the project, so the name comes first.
            naming: way == Way::New,
            name: if on_folders {
                self.project.name()
            } else {
                draft.name.clone()
            }
            .into(),
            creating: self.project.making() || draft.creating,
            made: self.made.is_some(),
            host_connected: list.as_ref().is_some_and(host_connected),
            still: false,
        };
        let on_this = |act: fn(&mut StartScreen, &mut Context<StartScreen>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut gpui_kit::App| {
                let _ = me.update(cx, act);
            }
        };
        let (stepping, signing, saved) = (me.clone(), me.clone(), self.saved.clone());
        let (installing, helping, checking) =
            (self.model.clone(), self.model.clone(), self.model.clone());
        let host = self.host.clone();
        let (picking, dropping, naming) = (
            self.project.clone(),
            self.project.clone(),
            self.project.clone(),
        );
        let (to_folders, renaming) = (self.draft.clone(), self.draft.clone());
        let mut welcome = Welcome::new("welcome", self.step, props)
            .find(self.find.clone())
            .on_step_change(move |step, _, cx| {
                let _ = stepping.update(cx, |this, cx| {
                    this.step = step;
                    cx.notify();
                });
            })
            .on_toured(move |_, _| welcome::mark_toured(&saved))
            .on_sign_in(move |id, _, cx| {
                let _ = signing.update(cx, |this, _| this.sign_in(id));
            })
            .on_check(move |_, _, _| checking.recheck())
            .on_recheck(on_this(|this, _| this.model.recheck()))
            .on_install(move |id, _, _| installing.install(id))
            .on_help(move |id, _, _| {
                if let Some(guide) = helping.agent(id).and_then(|agent| agent.guide) {
                    host.open_page(&guide);
                }
            })
            .on_pick(move |id, _, _| picking.toggle(id))
            .on_add(on_this(|this, _| this.project.add()))
            .on_drop(move |paths, _, _| {
                to_folders.on_way(Way::Folder);
                dropping.add_dropped(paths);
            })
            .on_name_change(move |name, _, _| {
                if on_folders {
                    naming.rename(name);
                } else {
                    renaming.rename(name);
                }
            })
            .on_create(on_this(|this, cx| this.make(cx)))
            .on_open(on_this(|this, cx| this.open(cx)))
            .project(self.ways(way))
            .foot(self.foot());
        // A clone's code lives where it came from: no step for it.
        if way != Way::Clone {
            // The two stand apart as the welcome's own parts do, `.body`'s gap between them.
            let hosts = El::new()
                .style("display", "flex")
                .style("flex-direction", "column")
                .style("gap", "18px")
                .child(self.services(ServiceKind::Hosts));
            welcome = welcome.hosts(match self.stays_here() {
                Some(stays) => hosts.child(stays),
                None => hosts,
            });
        }
        // Issues are a step only where a tracker can be connected; until the list is read, as though one can.
        if trackers_offered(list.as_ref()) {
            welcome = welcome.trackers(self.services(ServiceKind::Trackers));
        }
        if let Some(bring) = self.bring() {
            welcome = welcome.bring(bring);
        }
        let stopped = match way {
            Way::Folder => self.project.error(),
            _ => draft.error.map(|error| error.said),
        };
        if let Some(said) = stopped {
            welcome = welcome.error(WelcomeError {
                step: WelcomeStep::Project,
                said: said.into(),
            });
        } else if let Some(said) = error {
            welcome = welcome.error(WelcomeError {
                step: WelcomeStep::Agents,
                said: said.into(),
            });
        }
        div()
            .id("start")
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::key_down))
            .child(welcome)
            .children(self.unremoved())
    }
}
