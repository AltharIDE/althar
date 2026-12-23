//! A workspace on another computer with no projects yet, as its window opens on it (the renderer's `useWorkspaceWelcome.ts`
//! and `StartView.tsx`'s `EmptyHome`): the kit's welcome, over what is read of the workspace: what the machine is, its
//! agents and how each is signed in there, git, the code hosts it's connected to and the repositories it finds on its disk.
//! Each way in is the New project page, with the way chosen; a repository's address pasted anywhere is chosen to clone. An
//! agent signs in, and a code host connects, in place, where the workspace lets the window do it. This computer's own
//! projects whose code is on a host have a door of their own, to clone there.

use std::collections::HashSet;
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Workspace, elsewhere::model::Reach, elsewhere::model::RemoteWorkspace};
use althar_contract::{ConnectionList, Machine};
use althar_kit::css::{Module, el};
use althar_kit::foundations::{IconName, ProjectInk};
use althar_kit::primitives::Dialog;
use althar_kit_screens::workspace_welcome::{
    FoundThere, NeedState, WelcomeMark, WelcomeNeed, WorkspaceDisk, WorkspaceDoor,
    WorkspaceMachine, WorkspaceWelcome, WorkspaceWelcomeProps,
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Task, Window, div,
};

use super::model::StartModel;
use super::workspace_needs::{Kind, Need, Stands, needs_of, pasted_repository};
use crate::data::models::Models;
use crate::features::accounts::sign_in::AccountSignIn;
use crate::features::accounts::view::agent_sign_in;
use crate::features::connections::dialog_view::{ConnectDialog, Opening};
use crate::features::connections::model::ConnectionsModel;
use crate::features::connections::view::Connecting;
use crate::features::connections::ways::{service_brand, service_named};
use crate::features::new_project::draft::Way;
use crate::features::new_project::view::kit_ink;
use crate::features::workspaces::behind_view::{update_does, update_offered};
use crate::features::workspaces::manage::where_of;
use crate::features::workspaces::updating::{
    LAST_WITHOUT_MAKING_PROJECTS, LAST_WITHOUT_SETTING_UP, WorkspaceUpdating,
};
use crate::host::Hosted;
use crate::shared::models::agents::brand_of;
use crate::shared::repositories::host_lists::{HostLists, Look};
use crate::shared::words::ink_for;
use crate::state::Saved;
use crate::views::brands::{model_mark, service_mark};
use crate::views::live::{Live, scope};
use crate::views::{Bar, Goes, Going, NewStart};

static STYLES: Module = Module::new("renderer/features/start/Start.module.css");

/// How many repositories the clone door draws.
const DRAWN: usize = 5;

/// Seen once on a workspace, its tour is left out after.
fn toured_key(workspace: &str) -> String {
    format!("althar.homeToured:{workspace}")
}

/// Where a workspace is reached, over its name: its address's host, else its SSH target or its distro.
fn at_of(workspace: &RemoteWorkspace) -> String {
    match &workspace.reach {
        Reach::Https { https } => {
            let origin = &https.origin;
            (origin
                .split_once("://")
                .map_or(origin.as_str(), |(_, host)| host))
            .to_owned()
        }
        _ => where_of(workspace),
    }
}

fn machine_of(machine: &Machine) -> WorkspaceMachine {
    WorkspaceMachine {
        system: machine.system.clone().into(),
        cores: u32::try_from(machine.cores).unwrap_or_default(),
        memory: machine.memory.get(),
        disk: machine.disk.as_ref().map(|disk| WorkspaceDisk {
            free: disk.free.get(),
            size: disk.size.get(),
        }),
    }
}

/// A need as the kit draws it.
fn need_of(need: Need) -> WelcomeNeed {
    let (state, note) = match need.stands {
        Stands::Unchecked { why } => (NeedState::Unchecked { why: why.into() }, None),
        Stands::SignedOut { command } => (
            NeedState::SignedOut {
                command: command.into(),
            },
            None,
        ),
        Stands::Missing { guide } => (
            NeedState::Missing {
                guide: guide.map(Into::into),
            },
            None,
        ),
        Stands::Connect => (NeedState::Connect, None),
        Stands::Ready { note } => (NeedState::Ready, note),
    };
    let (brand, icon) = match need.kind {
        Kind::Agent => (brand_of(&need.id).map(model_mark), None),
        Kind::Git => (None, Some(IconName::Branch)),
        Kind::Host(service) => (Some(service_mark(service_brand(service))), None),
    };
    WelcomeNeed {
        id: need.id.into(),
        name: need.name.into(),
        brand,
        icon,
        note: note.map(Into::into),
        state,
    }
}

pub struct WorkspaceStart {
    workspace: Rc<Workspace>,
    /// The workspace, as saved.
    saved_as: RemoteWorkspace,
    model: Rc<StartModel>,
    accounts: Rc<AccountSignIn>,
    connections: Rc<ConnectionsModel>,
    dialog: Rc<ConnectDialog>,
    machine: Option<Watch<Machine>>,
    lists: HostLists,
    models: Models,
    host: Hosted,
    saved: Saved,
    goes: Goes,
    /// The tour was seen on this workspace as this one opened.
    toured: bool,
    _telling: Task<()>,
}

impl WorkspaceStart {
    pub fn new(
        live: Entity<Live>,
        saved_as: RemoteWorkspace,
        host: Hosted,
        goes: Goes,
        saved: Saved,
        cx: &mut Context<WorkspaceStart>,
    ) -> WorkspaceStart {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let model = StartModel::new(workspace.clone(), &scope, true, false);
        let connections = ConnectionsModel::new(workspace.clone(), &scope, true);
        let calls = workspace.calls().clone();
        let told = scope.clone();
        let machine = calls
            .can_call("GetMachine")
            .then(|| (workspace.reads()).watch(&keys::machine(), true, move || told.changed()));
        WorkspaceStart {
            accounts: AccountSignIn::new(model.clone(), host.clone(), &scope),
            dialog: ConnectDialog::new(
                workspace.clone(),
                host.clone(),
                connections.clone(),
                &scope,
            ),
            lists: HostLists::new(workspace.clone(), host.clone(), &scope),
            models: Models::of(&workspace),
            toured: saved.get(&toured_key(&workspace.id)).as_deref() == Some("1"),
            connections,
            machine,
            model,
            workspace,
            saved_as,
            host,
            saved,
            goes,
            _telling,
        }
    }

    /// The window came back to the front, as from a page an agent signed in on: each is asked again.
    pub fn came_forward(&self) {
        self.model.recheck();
        self.dialog.came_forward();
    }

    /// Signs an agent in by its first account there, or a new one where it has none.
    fn sign_in(&self, agent_id: &str) {
        let account =
            (self.model.agent(agent_id)).and_then(|agent| agent.accounts.into_iter().next());
        match account {
            Some(account) => self.accounts.again(agent_id, &account.id),
            None => self.accounts.add(agent_id),
        }
    }

    /// This computer's projects with their code on a host, each once.
    fn here(&self, list: Option<&ConnectionList>) -> Vec<WelcomeMark> {
        let mut seen = HashSet::new();
        (self.lists.projects_here(list).into_iter())
            .filter(|one| seen.insert(one.project_id.clone()))
            .take(DRAWN)
            .map(|one| WelcomeMark {
                ink: ProjectInk::ALL
                    .into_iter()
                    .find(|ink| ink.as_str() == one.ink)
                    .unwrap_or(ProjectInk::Clay),
                id: one.project_id.into(),
            })
            .collect()
    }

    /// What is read of the workspace, as the welcome draws it.
    fn props(&self, cx: &mut App) -> WorkspaceWelcomeProps {
        let calls = self.workspace.calls();
        let (makes, connects) = (
            calls.can_call("FindWorkspaceFolders"),
            calls.can_call("ConnectToken"),
        );
        // One that makes projects but can't be set up from here is offered its update for that too, under what it has.
        let behind = makes && !(calls.can_call("StartAccountSignIn") && connects);
        let offered = (!makes || behind).then(|| {
            let since = match makes {
                true => LAST_WITHOUT_SETTING_UP,
                false => LAST_WITHOUT_MAKING_PROJECTS,
            };
            update_offered(&self.workspace, since, cx)
        });
        let list = self.connections.list();
        self.lists.settle(list.as_ref());
        let machine = self.machine.as_ref().and_then(|machine| machine.data());
        let hosts = self.lists.shown(list.as_ref(), "", &[]);
        WorkspaceWelcomeProps {
            name: self.saved_as.name.clone().into(),
            at: at_of(&self.saved_as).into(),
            machine: machine.as_deref().map(machine_of),
            git: machine
                .as_ref()
                .and_then(|machine| machine.git.clone())
                .map(Into::into),
            needs: needs_of(
                self.model.status().as_deref(),
                machine.as_deref(),
                list.as_ref(),
                connects,
                &self.models.agents_off(),
            )
            .map(|needs| needs.into_iter().map(need_of).collect()),
            // The workspace's own repositories on its hosts, not this computer's, which have their door.
            repositories: (hosts.repositories.iter().flatten())
                .filter(|one| !one.id.starts_with("here:"))
                .take(DRAWN)
                .map(|one| WelcomeMark {
                    ink: kit_ink(ink_for(&one.id, &[])),
                    id: one.id.clone().into(),
                })
                .collect(),
            here: self.here(list.as_ref()),
            found: self.lists.look().read(|look| match look {
                Look::Looking => FoundThere::Looking,
                Look::Failed => FoundThere::Failed,
                Look::Found(found) => FoundThere::At(
                    (found.repositories.iter())
                        .map(|one| one.place.clone().into())
                        .collect(),
                ),
            }),
            update: offered.clone().flatten().filter(|_| !makes),
            behind: offered
                .flatten()
                .filter(|offer| behind && offer.release.is_none()),
            toured: self.toured,
        }
    }

    /// An agent signing in on the home, over its welcome: its ways, then each step of the one chosen; it closes as it ends.
    fn signing(&self) -> Option<AnyElement> {
        let flow = self.accounts.signing_in()?;
        let agent = self.model.agent(&flow.agent_id)?;
        let again = (flow.again.as_ref())
            .and_then(|id| agent.accounts.iter().find(|account| account.id == *id));
        let listed: Vec<_> = (agent.accounts.iter())
            .filter(|account| Some(&account.id) != flow.made.as_ref())
            .collect();
        let position = match again {
            None => listed.len() + 1,
            Some(again) => {
                (listed.iter().position(|one| one.id == again.id)).map_or(0, |at| at + 1)
            }
        };
        let title = (words().app.projects.start_view).sign_in_on(&agent.name, &self.saved_as.name);
        let name = again.map(|account| account.name.clone());
        let ends = self.accounts.clone();
        let body = agent_sign_in(
            SharedString::from("signing-there"),
            &agent,
            &self.accounts,
            position,
            name,
            &self.saved_as.name,
        )?;
        Some(
            Dialog::new("sign-in-there", title, move |_, _| ends.cancel())
                .width(480.)
                .holding(true)
                .child(body)
                .into_any_element(),
        )
    }
}

impl Render for WorkspaceStart {
    fn render(&mut self, _: &mut Window, cx: &mut Context<WorkspaceStart>) -> impl IntoElement {
        let calls = self.workspace.calls().clone();
        let props = self.props(cx);
        let me = cx.entity().downgrade();
        let does = |act: fn(&WorkspaceStart, &str)| {
            let me = me.clone();
            move |id: &SharedString, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, _| act(this, id));
            }
        };
        let (doors, pastes) = (self.goes.clone(), self.goes.clone());
        let (saved, key) = (self.saved.clone(), toured_key(&self.workspace.id));
        let host = self.host.clone();
        let since = match calls.can_call("FindWorkspaceFolders") {
            true => LAST_WITHOUT_SETTING_UP,
            false => LAST_WITHOUT_MAKING_PROJECTS,
        };
        let updates = |does: fn(&WorkspaceUpdating, &str)| {
            let workspace = self.workspace.clone();
            // Updated from here, the window reconnects onto the ways in: the tour is for another visit.
            let (saved, key) = (saved.clone(), key.clone());
            move |_: &mut Window, cx: &mut App| {
                saved.set(&key, "1");
                update_does(&workspace, does, since, cx);
            }
        };
        let welcome = WorkspaceWelcome::new("workspace-welcome", props)
            .on_update(updates(|model, _| model.update()))
            .on_cancel_update(updates(|model, _| model.cancel()))
            .on_check_again(updates(WorkspaceUpdating::check_again))
            .when(calls.can_call("StartAccountSignIn"), |welcome| {
                welcome.on_sign_in(does(|this, id| this.sign_in(id)))
            })
            .when(calls.can_call("ConnectToken"), |welcome| {
                welcome.on_connect(does(|this, id| {
                    if let Some(service) = service_named(id) {
                        this.dialog.open(Opening::One(Connecting {
                            service,
                            again: None,
                            server: false,
                        }));
                    }
                }))
            })
            .on_door(move |door, _, cx| {
                let way = match door {
                    WorkspaceDoor::Clone | WorkspaceDoor::Here => Way::Clone,
                    WorkspaceDoor::Folder => Way::Folder,
                    WorkspaceDoor::Fresh => Way::New,
                };
                doors.tell(Going::Bar(Bar::NewFrom(NewStart::Way(way))), cx);
            })
            .on_paste(move |text, _, cx| {
                let taken = pasted_repository(text).is_some();
                if taken {
                    let from = NewStart::Pasted(text.trim().to_owned());
                    pastes.tell(Going::Bar(Bar::NewFrom(from)), cx);
                }
                taken
            })
            .on_toured(move |_, _| saved.set(&key, "1"))
            .on_copy(|command, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(command.to_string()));
            })
            .on_guide(move |url, _, _| host.open_page(url));
        div()
            .size_full()
            .child(el(&STYLES, "window").element(welcome.flex_1().min_h_0()))
            .children(self.dialog.draw("connect-there", &self.saved_as.name))
            .children(self.signing())
    }
}
