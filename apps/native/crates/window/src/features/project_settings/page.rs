//! A project's settings (the renderer's `ProjectSettingsPage.tsx`), as a view of the project under its header, laid out as
//! Althar's own Settings are: down the side, its sections by what each is about, a violet dot by Code and issues where a
//! connection waits on the person, and at the foot, apart and in red, taking the project out of Althar, which asks first;
//! beside them, the section open. Each change goes out at once, and one that didn't hold says why where it was made.
//! Connecting a code host or tracker opens over the page. On another computer's workspace, each part is as it lets this
//! window have it (`holds_view`).

use std::collections::HashSet;
use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_contract::{ConnectionList, ProjectNoteKeptBy, WorksIn};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::IconName;
use althar_kit::primitives::HeadingLevel;
use althar_kit_chrome::remove_project::{RemoveProject, RemoveProjectProps};
use althar_kit_setup::project_notes::{KeptNote, ProjectNotes, ProjectNotesProps};
use althar_kit_setup::{
    SettingsGroup, SettingsLayout, SettingsNav, SettingsNavAction, SettingsNavProps,
    SettingsNavText, SettingsSection,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Task, Window, div,
};

use super::artifacts::ArtifactsModel;
use super::code_view::{Trackers, artifacts, fork_offer};
use super::general_view::general;
use super::model::ProjectSettingsModel;
use super::running_view::{Running, RunningLook};
use super::sections::{FIRST_PROJECT_SECTION, PROJECT_GROUPS, section_text};
use super::setups::SetupsModel;
use super::standing::connections_need_you;
use super::tasks_view::{Tasks, TasksLook};
use super::tracker::ProjectTrackerModel;
use crate::behind;
use crate::data::setting::Setting;
use crate::features::board::lanes::lanes_of;
use crate::features::board::screen::BoardScreen;
use crate::features::connections::dialog_view::ConnectDialog;
use crate::features::connections::model::ConnectionsModel;
use crate::features::project::front::{Tracker, tasks_of, trackers_of, trackers_with_binding};
use crate::features::repositories::clone_into::CloneInto;
use crate::features::repositories::model::RepositoriesModel;
use crate::features::repositories::page_view::RepositoryPage;
use crate::features::repositories::view::{OnConnect, repositories};
use crate::features::rules::model::RulesModel;
use crate::features::rules::view::{Rules, RulesLook};
use crate::features::runs::dialogs_view::RunDialogs;
use crate::features::runs::model::RunsModel;
use crate::features::settings::changed_by::ChangedBy;
use crate::features::settings::changed_by_view::changed_by;
use crate::features::workspaces::holds_view::{Holds, Part, Unshown};
use crate::features::workspaces::updating::{
    LAST_WITHOUT_INSTRUCTIONS, LAST_WITHOUT_PROJECT_SETTINGS,
};
use crate::host::Hosted;
use crate::model::{Scope, State};
use crate::navigation::Place;
use crate::shared::cards::put_on_host::{HostConnection, PutOnHost, host_choices};
use crate::shared::instructions::view::InstructionsSection;
use crate::shared::repositories::work_toward::WorkToward;
use crate::shared::window::pending_view::part_pending;
use crate::shared::words::{ago, short_folder, workspace_name};
use crate::views::live::{Live, scope};
use crate::views::{Goes, Going};

static STYLES: Module = Module::new("renderer/features/project/Project.module.css");

/// A section as another computer's workspace holds it: what it reads and changes there, and what is said where it isn't
/// shown. Code and issues holds its parts one by one.
fn part_of(section: &str, holds: &Holds) -> Option<Part> {
    let t = &words().app.settings.project_page.unshown;
    let (name, far) = (holds.name(), &words().app.connections.workspace_holds);
    let rules: &[&str] = &["GetProjectRules"];
    let set_rules: &[&str] = &["SetProjectRules"];
    let (id, reads, changes, icon, title, line): (_, &[&str], &[&str], _, _, _) = match section {
        "general" => (
            "held-general",
            &[],
            &["RenameProject", "SetProjectInk"],
            IconName::Gear,
            t.general(name),
            far.far("it"),
        ),
        "tasks" => (
            "held-tasks",
            rules,
            set_rules,
            IconName::Work,
            t.tasks(name),
            t.tasks_line(&far.far("it")),
        ),
        "rules" => (
            "held-rules",
            rules,
            set_rules,
            IconName::Lock,
            t.rules(name),
            t.rules_line(&far.far("them")),
        ),
        "running" => (
            "held-running",
            &[],
            &[
                "KeepRunnable",
                "DropRunnable",
                "OrderRunnables",
                "SetRepository",
            ],
            IconName::Play,
            t.running(name),
            far.far("it"),
        ),
        "instructions" => (
            "held-instructions",
            &["GetInstructions"],
            &["SetInstructions"],
            IconName::Pencil,
            t.instructions(name),
            t.instructions_line(&far.far("them")),
        ),
        "notes" => (
            "held-notes",
            &["GetProjectNotes"],
            &["EditProjectNote", "DropProjectNote"],
            IconName::Quote,
            t.notes(name),
            t.notes_line(&far.far("them")),
        ),
        _ => return None,
    };
    let since = match section {
        "instructions" => LAST_WITHOUT_INSTRUCTIONS,
        _ => LAST_WITHOUT_PROJECT_SETTINGS,
    };
    Some(Part {
        id,
        reads,
        changes,
        unshown: Unshown { icon, title, line },
        behind: behind!(shown, name, since),
    })
}

/// Whether a window on it may put a repository on a host: an older workspace doesn't let one on another computer.
fn publishes(workspace: &Workspace) -> bool {
    let calls = workspace.calls();
    calls.can_call("ListRepositoryOwners") && calls.can_call("PublishRepository")
}

fn repositories_part(holds: &Holds) -> Part {
    let t = &words().app.settings.code;
    Part {
        id: "held-repositories",
        reads: &[],
        changes: &["SetRepository", "AddRepositories", "LeaveOutRepository"],
        unshown: Unshown {
            icon: IconName::Branch,
            title: t.unshown_repositories(holds.name()),
            line: words().app.connections.workspace_holds.far("them"),
        },
        behind: behind!(shown, holds.name(), LAST_WITHOUT_PROJECT_SETTINGS),
    }
}

fn trackers_part(holds: &Holds) -> Part {
    let t = &words().app.settings.code;
    Part {
        id: "held-trackers",
        reads: &["GetProjectTracker"],
        changes: &[],
        unshown: Unshown {
            icon: IconName::Plug,
            title: t.unshown_trackers(holds.name()),
            line: t.unshown_trackers_line(&words().app.connections.workspace_holds.far("them")),
        },
        behind: behind!(shown, holds.name(), LAST_WITHOUT_PROJECT_SETTINGS),
    }
}

/// How long a note may be (the contract's `NOTE_LENGTH`).
const NOTE_LENGTH: usize = 300;

/// What of the page is the person's look at it: it goes with the page.
#[derive(Default)]
struct Look {
    /// The repository whose page is open in place of the section's, and the one last closed, whose card has the focus
    /// again.
    opened: Option<String>,
    closed: Option<SharedString>,
    /// The panel that chooses a repository to clone.
    putting: Option<Rc<PutOnHost>>,
}

/// The coordinator is asked to work out what the project runs: its conversation, the ask in its composer, unsent.
pub struct AskCoordinator;

/// The settings of a project, kept while its screen is.
pub struct ProjectSettingsScreen {
    workspace: Rc<Workspace>,
    host: Hosted,
    goes: Goes,
    /// The computer it is kept on, as the person knows it: This Mac, or a workspace's name.
    home: String,
    /// The same inside a sentence.
    place: String,
    section: String,
    /// The project's board: its tasks say what trackers it is on.
    board: Entity<BoardScreen>,
    model: Rc<ProjectSettingsModel>,
    repositories: RepositoriesModel,
    toward: Rc<WorkToward>,
    bound: Rc<ProjectTrackerModel>,
    artifacts: Rc<ArtifactsModel>,
    /// Its rules, here and not in their section, so a change on its way outlasts a look at another.
    rules: RulesModel,
    /// What agents changed of each section.
    changed: Rc<ChangedBy>,
    /// Althar's own settings: whether its seal goes on pull requests.
    althar: Setting,
    tasks: State<TasksLook>,
    ruling: State<RulesLook>,
    running: State<RunningLook>,
    runs: RunDialogs,
    setups: SetupsModel,
    connections: Rc<ConnectionsModel>,
    dialog: Rc<ConnectDialog>,
    instructions: Entity<InstructionsSection>,
    look: State<Look>,
    cloning: State<Option<Rc<CloneInto>>>,
    /// It was asked to be removed: once it is no longer listed, the window goes home.
    leaving: bool,
    scope: Scope,
    _telling: Task<()>,
}

impl ProjectSettingsScreen {
    /// `elsewhere`: the workspace, by name, where the window is on another computer's.
    pub fn new(
        project_id: &str,
        live: &Entity<Live>,
        board: Entity<BoardScreen>,
        host: Hosted,
        elsewhere: Option<&str>,
        goes: Goes,
        cx: &mut Context<ProjectSettingsScreen>,
    ) -> ProjectSettingsScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let connections = ConnectionsModel::new(workspace.clone(), &scope, true);
        let (writing, of) = (workspace.clone(), project_id.to_owned());
        ProjectSettingsScreen {
            home: workspace_name(workspace.id != HERE, elsewhere).title,
            place: workspace_name(workspace.id != HERE, elsewhere).name,
            section: FIRST_PROJECT_SECTION.to_owned(),
            board,
            model: ProjectSettingsModel::new(workspace.clone(), project_id, &scope),
            repositories: RepositoriesModel::new(
                workspace.clone(),
                host.clone(),
                project_id,
                &scope,
            ),
            toward: Rc::new(WorkToward::new(workspace.clone(), &scope, project_id)),
            bound: ProjectTrackerModel::new(workspace.clone(), project_id, &scope),
            rules: RulesModel::new(workspace.clone(), project_id, &scope),
            changed: Rc::new(ChangedBy::new(&workspace, Some(project_id), &scope)),
            althar: Setting::new(workspace.clone(), &scope, true),
            tasks: State::new(TasksLook::default(), &scope),
            ruling: State::new(RulesLook::default(), &scope),
            running: State::new(RunningLook::default(), &scope),
            runs: RunDialogs {
                opened: Rc::default(),
                model: RunsModel::new(workspace.clone(), project_id, &scope),
                showing: State::new(None, &scope),
                on_ask: {
                    let me = cx.entity().downgrade();
                    Rc::new(move |_, cx| {
                        let _ = me.update(cx, |_, cx| cx.emit(AskCoordinator));
                    })
                },
                after_edit: None,
            },
            setups: SetupsModel::new(workspace.clone(), project_id, &scope),
            artifacts: ArtifactsModel::new(workspace.clone(), project_id, &scope),
            dialog: ConnectDialog::new(
                workspace.clone(),
                host.clone(),
                connections.clone(),
                &scope,
            ),
            connections,
            instructions: cx.new(|cx| {
                let everywhere = goes.clone();
                InstructionsSection::new(writing, Some(of), cx).on_everywhere(move |_, cx| {
                    everywhere.tell(Going::OpenSettings(Some("instructions".to_owned())), cx);
                })
            }),
            look: State::new(Look::default(), &scope),
            cloning: State::new(None, &scope),
            leaving: false,
            scope,
            goes,
            host,
            workspace,
            _telling,
        }
    }

    pub fn section(&self) -> &str {
        &self.section
    }

    /// Opens a section; what was open in the one before is put away, but what the person is writing.
    pub fn open(&mut self, section: &str, cx: &mut Context<ProjectSettingsScreen>) {
        if section == self.section {
            return;
        }
        section.clone_into(&mut self.section);
        self.put_away(cx);
    }

    /// Leaving for another of the project's views puts away what was open in the section, as the web's section goes with
    /// the page; what the person is writing stays.
    pub fn put_away(&mut self, cx: &mut Context<ProjectSettingsScreen>) {
        self.look.set(Look::default());
        self.tasks.set(TasksLook::default());
        self.ruling.set(RulesLook::default());
        self.running.set(RunningLook::default());
        self.runs.show(None);
        if let Some(panel) = self.cloning.update(Option::take) {
            panel.put_away();
        }
        cx.notify();
    }

    pub fn set_shown(&self, shown: bool, cx: &App) {
        self.model.set_shown(shown);
        self.repositories.set_shown(shown);
        self.changed.set_shown(shown);
        self.runs.model.set_shown(shown);
        self.instructions.read(cx).set_shown(shown);
    }

    /// Whether something is open over the page, which has the keys from the press that opened it.
    pub fn covered(&self) -> bool {
        self.dialog.is_open() || self.model.removing() || self.runs.showing.read(Option::is_some)
    }

    /// The window came back to the front, as from a service's page a token was made on.
    pub fn came_forward(&self) {
        self.dialog.came_forward();
        if let Some(panel) = self.cloning.cloned() {
            panel.came_forward();
        }
    }

    /// The trackers it is on: the one it is bound to first, then those its tasks' issues are on.
    fn trackers(&self, list: Option<&ConnectionList>, cx: &App) -> Vec<Tracker> {
        let board = self.board.read(cx);
        let learned = board.model().board().map(|snapshot| {
            let lanes = lanes_of(
                &snapshot,
                &board.model().actions().merging(),
                &HashSet::new(),
            );
            trackers_of(&tasks_of(&lanes), list)
        });
        trackers_with_binding(
            &learned.unwrap_or_default(),
            self.bound.bound().as_ref(),
            list,
            self.bound.container_key(list).as_deref(),
        )
    }

    fn on_connect(&self) -> OnConnect {
        let dialog = self.dialog.clone();
        Rc::new(move |opening, _, _| dialog.open(opening))
    }

    /// Goes to a section of Althar's own settings.
    fn to_settings(&self, section: &'static str) -> impl Fn(&mut Window, &mut App) + 'static {
        let goes = self.goes.clone();
        move |_, cx| goes.tell(Going::OpenSettings(Some(section.to_owned())), cx)
    }

    /// A repository's own page, where one is open.
    fn repository(&self, list: Option<&ConnectionList>) -> Option<AnyElement> {
        let opened = self.look.read(|look| look.opened.clone())?;
        let all = self.repositories.repositories()?;
        let repository = all.iter().find(|one| one.id == opened)?;
        let (look, back) = (self.look.clone(), self.look.clone());
        let (workspace, scope) = (self.workspace.clone(), self.scope.clone());
        let project_id = self.model.project_id().to_owned();
        let (one, known) = (repository.clone(), list.cloned());
        let closed = SharedString::from(opened);
        Some(
            RepositoryPage {
                repository,
                model: &self.repositories,
                toward: &self.toward,
                list,
                host: &self.host,
                place: &self.place,
                publishes: publishes(&self.workspace),
                putting: self.look.read(|look| look.putting.clone()),
                on_put: Rc::new(move |connection_id| {
                    let choices = host_choices(known.as_ref());
                    let Some(connection) =
                        choices.ready.iter().find(|each| each.id == connection_id)
                    else {
                        return;
                    };
                    let thing = choices
                        .hosts
                        .iter()
                        .find(|each| each.id == connection_id)
                        .map_or("", |each| each.thing);
                    let branch = one
                        .branch
                        .clone()
                        .or_else(|| one.default_branch.clone())
                        .unwrap_or_else(|| "main".to_owned());
                    let ends = || {
                        let look = look.downgrade();
                        move || {
                            if let Some(look) = look.upgrade() {
                                look.update(|look| look.putting = None);
                            }
                        }
                    };
                    let form = PutOnHost::new(
                        workspace.clone(),
                        &scope,
                        &project_id,
                        &one.id,
                        &one.name,
                        &branch,
                        HostConnection {
                            id: connection.id.clone(),
                            name: connection.name.clone(),
                            product: connection.product,
                            thing: thing.to_owned(),
                        },
                        ends(),
                        ends(),
                    );
                    look.update(|look| look.putting = Some(Rc::new(form)));
                }),
                on_connect: self.on_connect(),
                on_back: Rc::new(move || {
                    back.set(Look {
                        closed: Some(closed.clone()),
                        ..Look::default()
                    });
                }),
            }
            .draw(),
        )
    }

    fn code(
        &self,
        trackers: &[Tracker],
        list: Option<&ConnectionList>,
        holds: &Holds,
    ) -> Vec<AnyElement> {
        if let Some(page) = self.repository(list) {
            return holds.part(repositories_part(holds), || vec![page]);
        }
        let (cloning, scope) = (self.cloning.clone(), self.scope.clone());
        let (workspace, host) = (self.workspace.clone(), self.host.clone());
        let (model, look) = (self.repositories.clone(), self.look.clone());
        let mut body = fork_offer(&self.repositories);
        let mut listed = vec![repositories(
            &self.place,
            &self.repositories,
            list,
            &self.cloning,
            move |_, _| {
                // Open, it is put away; put away, or never opened, it opens.
                let open = cloning.update(Option::take).filter(|panel| !panel.done());
                match open {
                    Some(panel) => panel.put_away(),
                    None => cloning.set(Some(CloneInto::new(
                        workspace.clone(),
                        host.clone(),
                        model.clone(),
                        &scope,
                    ))),
                }
            },
            self.on_connect(),
            Rc::new(move |id, _, _| {
                look.set(Look {
                    opened: Some(id.to_string()),
                    ..Look::default()
                });
            }),
            self.look.read(|look| look.closed.clone()),
        )];
        body.extend(holds.part(repositories_part(holds), || std::mem::take(&mut listed)));
        body.extend(holds.part(trackers_part(holds), || {
            vec![
                Trackers {
                    trackers,
                    list,
                    bound: &self.bound,
                    host: &self.host,
                    on_connect: self.on_connect(),
                    on_manage: Rc::new(self.to_settings("code-hosts")),
                }
                .draw(),
            ]
        }));
        let all = self.repositories.repositories().unwrap_or_default();
        body.push(artifacts(&self.artifacts, &all));
        body
    }

    /// The notes its coordinator keeps, newest first, each saying who kept it and when.
    fn notes(&self) -> Vec<AnyElement> {
        let Some(notes) = self.model.notes() else {
            let reading = words().app.shared.pending.page;
            return vec![part_pending("notes-reading", reading).into_any_element()];
        };
        let kept = &words().app.settings.notes.kept;
        let now = althar_words::clock::now();
        let (editing, dropping, putting_back) =
            (self.model.clone(), self.model.clone(), self.model.clone());
        let notes = notes
            .iter()
            .rev()
            .map(|note| KeptNote {
                id: note.id.clone().into(),
                body: note.body.clone().into(),
                kept: Some(
                    format!(
                        "{} · {}",
                        match note.kept_by {
                            ProjectNoteKeptBy::Coordinator => kept.coordinator,
                            ProjectNoteKeptBy::Person => kept.person,
                        },
                        ago(&note.created_at, now)
                    )
                    .into(),
                ),
            })
            .collect();
        vec![
            ProjectNotes::new(
                "project-notes",
                ProjectNotesProps {
                    notes,
                    limit: Some(NOTE_LENGTH),
                    error: self.model.note_failed().map(Into::into),
                    ..ProjectNotesProps::default()
                },
            )
            .on_edit(move |id, body, _, _| editing.edit_note(id, body))
            .unsent(
                (self.model.notes_unsent().into_iter()).map(|(id, said)| (id.into(), said.into())),
            )
            .on_put_back(move |id, _, _| putting_back.put_note_back(id))
            .on_remove(move |id, _, _| dropping.drop_note(id))
            .into_any_element(),
        ]
    }

    /// Down the side: the sections, and taking the project out of Althar.
    fn side(&self, needs_you: bool, cx: &Context<ProjectSettingsScreen>) -> SettingsNav {
        let t = &words().app.settings.project_page;
        let groups = PROJECT_GROUPS
            .iter()
            .map(|group| {
                SettingsGroup::Plain(
                    group
                        .iter()
                        .map(|id| {
                            let (title, icon) = section_text(id);
                            SettingsSection {
                                id: (*id).into(),
                                title: title.into(),
                                icon,
                                yours: *id == "code" && needs_you,
                            }
                        })
                        .collect(),
                )
            })
            .collect();
        let (opening, asking) = (cx.entity().downgrade(), self.model.clone());
        SettingsNav::new(
            "project-settings-nav",
            SettingsNavProps {
                label: t.label.into(),
                groups,
                value: self.section.clone().into(),
                // Removed only where the workspace lets this window: another computer's keeps its projects' removal.
                action: (self.workspace.calls()).can_call("RemoveProject").then(|| {
                    SettingsNavAction {
                        title: t.remove.into(),
                        icon: IconName::Close,
                        danger: true,
                    }
                }),
                text: SettingsNavText::default(),
            },
        )
        .on_change(move |section, _, cx| {
            let _ = opening.update(cx, |this, cx| this.open(section, cx));
        })
        .on_select(move |_, _| asking.ask_remove(true))
    }

    /// Asks whether to take it out of Althar.
    fn removing(&self, cx: &Context<ProjectSettingsScreen>) -> Option<AnyElement> {
        let project = self.model.project().filter(|_| self.model.removing())?;
        let (model, closing) = (self.model.clone(), self.model.clone());
        let me = cx.entity().downgrade();
        Some(
            RemoveProject::new(
                "remove-project",
                RemoveProjectProps {
                    project: project.name.clone().into(),
                    working: project.working.0 as u32,
                    worktrees: project
                        .worktrees
                        .as_deref()
                        .map(|at| short_folder(at).into()),
                    busy: self.model.busy(),
                    error: self.model.error().map(Into::into),
                },
            )
            .on_remove(move |_, cx| {
                let _ = me.update(cx, |this, _| this.leaving = true);
                model.remove();
            })
            .on_close(move |_, _| closing.ask_remove(false))
            .into_any_element(),
        )
    }
}

impl gpui_kit::EventEmitter<AskCoordinator> for ProjectSettingsScreen {}

impl Render for ProjectSettingsScreen {
    fn render(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ProjectSettingsScreen>,
    ) -> impl IntoElement {
        // Taken out of Althar: nothing of it is left to show.
        if self.leaving && !self.model.busy() {
            self.leaving = false;
            if self.model.project().is_none() {
                self.goes
                    .go(Place::home().in_workspace(self.workspace.id.clone()), cx);
            }
        }
        let list = self.connections.list();
        let trackers = self.trackers(list.as_ref(), cx);
        let all = self.repositories.repositories();
        let needs_you = connections_need_you(
            all.as_ref().map(|all| all.as_slice()),
            &trackers,
            list.as_ref(),
        );
        let holds = Holds::of(&self.workspace, self.home.clone());
        let body = match self.section.as_str() {
            "code" => self.code(&trackers, list.as_ref(), &holds),
            "instructions" => vec![self.instructions.clone().into_any_element()],
            "notes" => self.notes(),
            "rules" => Rules {
                model: &self.rules,
                look: &self.ruling,
            }
            .draw(),
            "tasks" => {
                let me = cx.entity().downgrade();
                Tasks {
                    model: &self.model,
                    rules: &self.rules,
                    toward: &self.toward,
                    repositories: all.clone(),
                    look: &self.tasks,
                    seal: self.althar.settings().is_none_or(|all| all.review_seal.on),
                    on_code: Rc::new(move |_, cx| {
                        let _ = me.update(cx, |this, cx| this.open("code", cx));
                    }),
                }
                .draw()
            }
            "general" => general(&self.model, &self.home, self.to_settings("computers")),
            _ => {
                let me = cx.entity().downgrade();
                Running {
                    dialogs: &self.runs,
                    setups: &self.setups,
                    repositories: all.clone(),
                    worktrees: self.model.project().and_then(|project| project.worktrees),
                    works_in: self
                        .model
                        .rules()
                        .map_or(WorksIn::Worktree, |rules| rules.works_in),
                    look: &self.running,
                    on_works_in: Rc::new(move |_, cx| {
                        let _ = me.update(cx, |this, cx| this.open("tasks", cx));
                    }),
                }
                .draw()
            }
        };
        // As the page's `.body` sets its sections apart.
        let body = match part_of(&self.section, &holds) {
            Some(part) => holds.part(part, || body),
            None => body,
        };
        let changed = changed_by(&self.changed, &format!("project/{}", self.section));
        let body = (changed.into_iter().chain(body)).fold(
            El::new().style("display", "grid").style("gap", "30px"),
            El::element,
        );
        let side = El::new().element(self.side(needs_you, cx));
        let layout = SettingsLayout::new(
            "project-settings",
            self.section.clone(),
            section_text(&self.section).0,
            side,
            body,
        )
        .heading_level(HeadingLevel::H2);
        let page = el(&STYLES, "settings")
            .on(div().id("project-settings-page").size_full())
            .element(layout);
        div()
            .size_full()
            .child(page)
            .children(self.dialog.draw("connect", &self.home))
            .children(self.removing(cx))
    }
}
