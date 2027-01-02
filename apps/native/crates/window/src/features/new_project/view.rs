//! A new project's tab (the renderer's `features/newProject/NewProjectView.tsx`): the kit's NewProject, the project as it
//! takes shape, named on its left, set up on its right ([`super::side_view`]), a host or tracker connected in place where
//! it's asked for. Made, the tab becomes the project's own; closed, or left with Escape, nothing is made.
//!
//! On another computer's workspace, its folders are those it found there; one from before windows made projects there is
//! asked to update. A folder chosen in a WSL distro is offered as a project there, in the folders' place.

use std::path::PathBuf;
use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::PlanStep;
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{CodeHost as KitHost, ProjectInk};
use althar_kit::primitives::{Heading, HeadingLevel, LinkButton};
use althar_kit_screens::{
    NewProject, NewProjectFinding, NewProjectFound, NewProjectProps, NewProjectRepository,
    NewProjectSuggestion,
};
use althar_kit_setup::OtherTools;
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Entity, ExternalPaths, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
};

use super::draft::{DraftError, DraftFix, Way};
use super::model::{CodeHost, Finding, NewProjectModel, Offered, Shown, Suggestion};
use super::side_view::{HEIGHT, OnProject, Side};
use crate::features::connections::dialog_view::{ConnectDialog, opening_for};
use crate::features::connections::model::ConnectionsModel;
use crate::features::elsewhere::model::{At as LookAt, ElsewhereModel};
use crate::features::elsewhere::tiles_view::tile_of;
use crate::features::elsewhere::unsent::UnsentBringIns;
use crate::features::workspaces::behind_view::{Behind, WorkspaceBehind};
use crate::features::workspaces::updating::LAST_WITHOUT_MAKING_PROJECTS;
use crate::host::{Hosted, Platform};
use crate::navigation::Place;
use crate::shared::words::device;
use crate::state::Saved;
use crate::views::brands::service_mark;
use crate::views::live::{Live, scope};
use crate::views::{Bar, Goes, Going, NewStart};

static STYLES: Module = Module::new("renderer/features/newProject/NewProject.module.css");

/// The kit's ink for the contract's (`kitInk`).
pub fn kit_ink(ink: althar_contract::ProjectInk) -> ProjectInk {
    ProjectInk::ALL
        .into_iter()
        .find(|one| one.as_str() == ink.as_str())
        .unwrap_or(ProjectInk::Clay)
}

/// The contract's ink for the kit's (`contractInk`).
pub fn contract_ink(ink: ProjectInk) -> althar_contract::ProjectInk {
    althar_contract::ProjectInk::ALL
        .iter()
        .copied()
        .find(|one| one.as_str() == ink.as_str())
        .unwrap_or(althar_contract::ProjectInk::Clay)
}

fn host_of(host: CodeHost) -> KitHost {
    KitHost {
        name: host.name.into(),
        brand: host.brand.map(service_mark),
    }
}

fn found_of(found: Offered) -> NewProjectFound {
    let each = |all: Vec<Suggestion>| {
        all.into_iter()
            .map(|one| NewProjectSuggestion {
                id: one.id.into(),
                name: one.name.into(),
                place: one.place.into(),
                project: one.project.map(Into::into),
            })
            .collect()
    };
    NewProjectFound {
        like: found.like.map(Into::into),
        first: each(found.first),
        more: each(found.more),
    }
}

fn finding_of(finding: &Finding) -> NewProjectFinding {
    match finding.clone() {
        Finding::Connected {
            id,
            host,
            owners,
            account,
        } => NewProjectFinding::Connected {
            id: id.into(),
            host: host_of(host),
            owners: owners.into_iter().map(Into::into).collect(),
            account: account.into(),
        },
        Finding::Unconnected {
            id,
            host,
            remote,
            changes,
            ..
        } => NewProjectFinding::Unconnected {
            id: id.into(),
            host: host_of(host),
            remote: remote.into(),
            changes: changes.into(),
        },
        Finding::Shared { id, name, project } => NewProjectFinding::Shared {
            id: id.into(),
            name: name.into(),
            project: project.into(),
        },
    }
}

/// What the tab bar draws of a project being made.
pub struct NewTab {
    pub id: String,
    pub name: String,
    pub ink: ProjectInk,
}

/// A new project's page.
pub struct NewProjectScreen {
    model: Rc<NewProjectModel>,
    elsewhere: Rc<ElsewhereModel>,
    workspace: Rc<Workspace>,
    host: Hosted,
    /// A folder's host, not connected: its walk in, over the page, as a project's settings open it.
    dialog: Rc<ConnectDialog>,
    connections: Rc<ConnectionsModel>,
    goes: Goes,
    /// Folders are held over it.
    over: bool,
    _telling: Task<()>,
}

impl NewProjectScreen {
    pub fn new(
        live: Entity<Live>,
        host: Hosted,
        goes: Goes,
        saved: Saved,
        away: Option<String>,
        cx: &mut Context<NewProjectScreen>,
    ) -> NewProjectScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let connections = ConnectionsModel::new(workspace.clone(), &scope, true);
        NewProjectScreen {
            dialog: ConnectDialog::new(
                workspace.clone(),
                host.clone(),
                connections.clone(),
                &scope,
            ),
            connections,
            model: NewProjectModel::new(workspace.clone(), host.clone(), away.as_deref(), &scope),
            elsewhere: Rc::new(ElsewhereModel::new(
                workspace.clone(),
                UnsentBringIns::new(saved),
                None,
                &scope,
            )),
            workspace,
            host,
            goes,
            over: false,
            _telling,
        }
    }

    /// It draws from what is read already: the page is there from the press.
    pub fn ready(&self) -> bool {
        true
    }

    /// Its tab, named as the project is; none once it is made, its project's tab standing in its place.
    pub fn tab(&self) -> Option<NewTab> {
        let draft = self.model.draft();
        let name = draft.name.trim();
        (!draft.made).then(|| NewTab {
            name: if name.is_empty() {
                words().app.projects.project_tabs.new_project.to_owned()
            } else {
                name.to_owned()
            },
            ink: kit_ink(self.model.ink()),
            id: draft.id,
        })
    }

    /// Its tab closes: nothing is made, and what still runs opens nothing.
    /// Folders dropped for it elsewhere in the window, as if on its page.
    pub fn drop_in(&self, folders: &[PathBuf]) {
        self.model.drop_in(folders);
    }

    /// Begun from its workspace's welcome: the way chosen, or a repository's address, chosen to clone.
    pub fn begin_from(&self, from: &NewStart) {
        match from {
            NewStart::Way(way) => self.model.on_way(*way),
            NewStart::Pasted(address) => self.model.clone_pasted(address),
            NewStart::Folder(path) => self.model.add_path(path),
        }
    }

    pub fn close(&self) {
        self.model.close();
    }

    /// The window came back to the front, as from a host's page.
    pub fn came_forward(&self) {
        self.model.came_forward();
        self.dialog.came_forward();
    }

    /// Makes it: the page stays, each part ticking as it is done, until made, so a refusal lands in it.
    fn create(&mut self, cx: &mut Context<NewProjectScreen>) {
        let (making, on_folders) = (
            self.model.create(),
            self.model.shown().setup.way == Way::Folder,
        );
        cx.spawn(async move |this, cx| {
            let Some(made) = making.await else { return };
            let _ = this.update(cx, |this, cx| {
                // What was picked comes in behind the tab, which opens on the project at once: its board shows each as
                // it comes.
                if on_folders {
                    let bringing = this.elsewhere.bring(&made.id, Vec::<PlanStep>::new());
                    this.workspace.runtime().spawn.spawn(Box::pin(async move {
                        bringing.await;
                    }));
                }
                let project = Place::project(made.id).in_workspace(this.workspace.id.clone());
                this.goes.tell(Going::Bar(Bar::Made(project)), cx);
            });
        })
        .detach();
    }

    /// What stopped it, in words, with what puts it right where something does.
    fn error(&self, error: &DraftError, on_open: &OnProject) -> El {
        let t = &words().app.projects.new_project_view;
        let said = El::new().tag("span").text(format!("{} ", error.said));
        match &error.fix {
            None => said,
            Some(DraftFix::Access) if self.host.platform() == Platform::Mac => {
                let host = self.host.clone();
                said.inline(
                    LinkButton::new("access", t.access)
                        .on_click(move |_, _, _| host.open_folder_access()),
                )
            }
            Some(DraftFix::Access) => {
                let model = self.model.clone();
                said.inline(
                    LinkButton::new("choose-another", t.choose_another)
                        .on_click(move |_, _, _| model.choose_folders()),
                )
            }
            Some(DraftFix::Open(project)) => {
                let (open, id) = (on_open.clone(), project.id.clone());
                said.inline(
                    LinkButton::new("open-project", t.open(&project.name))
                        .on_click(move |_, window, cx| open(&id, window, cx)),
                )
            }
            Some(DraftFix::Sso(None)) => said,
            Some(DraftFix::Sso(Some(url))) => {
                let (host, url) = (self.host.clone(), url.clone());
                said.inline(
                    LinkButton::new("sign-in", t.sign_in)
                        .on_click(move |_, _, _| host.open_page(&url)),
                )
            }
        }
    }

    /// What other tools left in the folders chosen, to bring in as it is made.
    fn left(&self) -> Option<El> {
        let tiles = self.elsewhere.tiles();
        if tiles.is_empty() {
            return None;
        }
        let t = &words().app.connections.elsewhere;
        let picking = self.elsewhere.clone();
        Some(
            el(&STYLES, "elsewhere")
                .tag("section")
                .on(div()
                    .id("left-elsewhere")
                    .role(Role::Region)
                    .aria_label(t.heading))
                .child(
                    el(&STYLES, "elsewhereHead")
                        .child(
                            el(&STYLES, "elsewhereTitle")
                                .tag("h2")
                                .styling(Heading::new("left-heading", HeadingLevel::H2, t.heading)),
                        )
                        .child(el(&STYLES, "elsewhereLine").tag("p").text(t.line)),
                )
                .element(
                    OtherTools::new(
                        "left",
                        tiles.into_iter().map(tile_of).collect(),
                        self.elsewhere.picked().into_iter().map(SharedString::from),
                    )
                    .on_pick(move |keys, on, _, _| {
                        let keys: Vec<&str> = keys.iter().map(|key| key.as_ref()).collect();
                        picking.on_pick(&keys, on);
                    }),
                ),
        )
    }

    fn page(&self, shown: Shown, cx: &mut Context<NewProjectScreen>) -> NewProject {
        let t = &words().app.projects.new_project_view;
        let (goes, on) = (self.goes.clone(), self.workspace.id.clone());
        let on_open: OnProject = Rc::new(move |id: &str, _: &mut Window, cx: &mut App| {
            goes.go(Place::project(id).in_workspace(on.clone()), cx);
        });
        let on_folders = shown.setup.way == Way::Folder;
        let side = El::new().child(
            Side {
                model: &self.model,
                shown: &shown,
                over: self.over && cx.has_active_drag() && !self.model.place().remote,
                on_open: on_open.clone(),
                first: None,
                height: HEIGHT,
            }
            .draw(),
        );
        let left = on_folders.then(|| self.left()).flatten();
        let side = side.when_some(left, El::child);
        let foot_note = shown.setup.foot_note.clone().or_else(|| {
            let go = self.elsewhere.go().filter(|_| on_folders)?;
            Some(words().app.connections.elsewhere.and_then(&go))
        });
        let error = shown
            .draft
            .error
            .as_ref()
            .map(|error| self.error(error, &on_open));
        let props = NewProjectProps {
            seed: shown.draft.id.clone().into(),
            name: shown.draft.name.clone().into(),
            ink: kit_ink(shown.ink),
            taken: shown
                .taken
                .iter()
                .map(|(ink, name)| (kit_ink(*ink), name.clone().into()))
                .collect(),
            made_of: shown
                .made_of
                .iter()
                .map(|one| NewProjectRepository {
                    id: one.id.clone().into(),
                    name: one.name.clone().into(),
                    host: one.host.clone().map(host_of),
                })
                .collect(),
            reading: shown.reading,
            found: shown.found.map(found_of),
            findings: shown.findings.iter().map(finding_of).collect(),
            creating: shown.draft.creating,
            // Where it brings back a project removed from Althar: said before it is pressed.
            create: shown
                .setup
                .back
                .as_ref()
                .map(|back| t.bring_back(&back.name).into()),
            needs_folder: Some(t.page(&self.model.place().name, "").needs_folder.into()),
        };
        let (naming, inking, dropping, adding, connecting) = (
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
            self.dialog.clone(),
        );
        let list = self.connections.list();
        let findings = shown.findings;
        let (creating, closing) = (cx.entity().downgrade(), self.goes.clone());
        NewProject::new("new-project", props, side)
            .foot_note(foot_note)
            .error(error)
            .on_name_change(move |name, _, _| naming.rename(name))
            .on_ink_change(move |ink, _, _| inking.colour(contract_ink(ink)))
            .on_drop(move |paths, _, _| {
                // Nothing dropped is on another computer.
                if !dropping.place().remote {
                    dropping.drop_in(paths);
                }
            })
            .on_add(move |id, _, _| adding.add(id))
            .on_connect(move |id, _, _| {
                let product = findings.iter().find_map(|finding| match finding {
                    Finding::Unconnected {
                        id: of, product, ..
                    } if *of == id.as_ref() => Some(*product),
                    _ => None,
                });
                if let Some(product) = product {
                    connecting.open(opening_for(list.as_ref(), product, Some(id)));
                }
            })
            .on_create(move |_, cx| {
                let _ = creating.update(cx, |this, cx| this.create(cx));
            })
            .on_cancel(move |_, cx| closing.tell(Going::Bar(Bar::CloseNew), cx))
    }
}

impl NewProjectScreen {
    /// A workspace from before windows made projects there is asked to update: nothing on this page would work on it.
    fn asks_to_update(&self) -> El {
        let name = &self.model.place().name;
        let welcome = words().kit.screens.workspace_welcome(device().this);
        let line = Behind {
            update: welcome.older(name),
            coming: welcome.unreleased.arrival(name),
            since: LAST_WITHOUT_MAKING_PROJECTS,
        };
        el(&STYLES, "window").child(el(&STYLES, "older").tag("main").element(WorkspaceBehind {
            workspace: self.workspace.clone(),
            name: name.clone(),
            line,
        }))
    }
}

impl Drop for NewProjectScreen {
    /// Its tab closed: nothing is made, and what still runs opens nothing.
    fn drop(&mut self) {
        self.model.close();
    }
}

impl Render for NewProjectScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<NewProjectScreen>) -> impl IntoElement {
        if self.model.older() {
            return self.asks_to_update().into_any_element();
        }
        let shown = self.model.shown();
        // What other tools left in the folders chosen, read before the project is made and brought in once it is.
        let mut grants: Vec<String> = Vec::new();
        for folder in &shown.draft.folders {
            // Not on another computer's workspace, where other tools' work isn't read.
            if shown.setup.way == Way::Folder
                && !self.model.place().remote
                && !grants.contains(&folder.grant)
            {
                grants.push(folder.grant.clone());
            }
        }
        self.elsewhere
            .look_at((!grants.is_empty()).then_some(LookAt::Grants(grants)));
        let page = self.page(shown, cx);
        div()
            .id("new-project-window")
            .size_full()
            .on_drag_move::<ExternalPaths>(cx.listener(
                |this, event: &gpui_kit::DragMoveEvent<ExternalPaths>, _, cx| {
                    let over = event.bounds.contains(&event.event.position);
                    if this.over != over {
                        this.over = over;
                        cx.notify();
                    }
                },
            ))
            .child(el(&STYLES, "window").element(page))
            .children(self.dialog.draw("connect-host", &self.model.place().name))
            .into_any_element()
    }
}
