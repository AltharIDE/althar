//! `setup/Computers/Computers`: Settings › Computers, where the workspace's agents run (ADR-103). Sections, as Settings
//! has them: Home, the computer that keeps the projects, with its readings as its load popover has them; Workers, the
//! computers it runs tasks on, each as many side by side as its own Agents at once; and Cloud, Althar Cloud's line,
//! only once a workspace has it. A computer opens out in place, with a way back: its readings beside what it is, its
//! settings under them, and taking it out apart at the foot ([`super::workspace_sheet`], [`super::worker_sheet`]).
//!
//! The web's `ControlDetail` takes the words of its way back (`text`); the native one doesn't, so `detail` draws it
//! here on the same module. `AddTile` takes children on the web and words only here, so `add_tile` is drawn here too.

use std::rc::Rc;

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Brand, Icon, IconName},
    observe::ObservePart as _,
    primitives::{
        ClickHandler, Heading, HeadingLevel, IconButton, IconButtonSize, LinkButton, LoadAgents,
        LoadGlance, LoadReadings, Pressable, WorkerState, percent,
    },
};
use althar_words::{
    args::{Worker, WorkerAgentsItem, WorkerAtOnce, WorkerCantFetchItem, WorkerTasksItem},
    types::ComputersText,
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{
    worker_reach_strip::{STYLES, WorkerReachView},
    worker_sheet::{WorkerSheet, WorkerSignInView},
    worker_update::{UpdatingWorker, WorkerTask, WorkerUpdateView, fleet_update, short_update},
    worker_update_strip::WorkerUpdateStrip,
    workspace_sheet::WorkspaceSheet,
};
use crate::{
    SettingGroup,
    cloud::{CloudLine, CloudUse},
    control_center::focus_where_lost,
    preferences::AtOnceMachine,
};

/// `ControlCenter.module.css`: the module's own card, the way back and the head of a page.
pub(super) static CONTROL: Module = Module::new("setup/ControlCenter/ControlCenter.module.css");

/// `ToolTiles.module.css`: the sheet a computer opens out on, and its foot.
pub(super) use crate::tool_tiles::STYLES as TILES;

pub(super) type Then = Rc<dyn Fn(&mut Window, &mut App)>;
pub(super) type One = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub(super) type Open = Rc<dyn Fn(Option<&str>, &mut Window, &mut App)>;
pub(super) type AtOnce = Rc<dyn Fn(&str, Option<u32>, &mut Window, &mut App)>;
pub(super) type Picked = Rc<dyn Fn(&str, &[String], &mut Window, &mut App)>;
pub(super) type Two = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub(super) type Ids = Rc<dyn Fn(&[String], &mut Window, &mut App)>;

/// An id under `id`.
pub(super) fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// The workspace, as Computers has it: its name, how hard it works, its agents.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerWorkspace {
    /// As the window names it: This Mac, or the workspace's own name.
    pub name: String,
    /// How hard it works; none before the first reading, or where it can't be read.
    pub load: Option<LoadGlance>,
    pub agents: Option<LoadAgents>,
}

/// A task at work on a worker.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerTask {
    pub id: String,
    pub title: String,
    pub project: String,
}

/// How many of the workspace's tasks a worker runs at once.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerAtOnce {
    pub count: u32,
    #[serde(default)]
    pub own: bool,
    pub machine: AtOnceMachine,
}

/// One of the agents a worker can run.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerAgent {
    pub id: Option<String>,
    pub name: String,
    pub mark: Option<Brand>,
    pub signed_in: Option<bool>,
    /// Whether its check started it, signed in; false with why, in its own words, where it said (`problem`).
    pub started: Option<bool>,
    pub problem: Option<String>,
    /// Check again runs the worker's check now, for one that couldn't start.
    pub checking: Option<bool>,
    /// What the last Check again came to.
    pub note: Option<String>,
    pub unsupported: Option<bool>,
    pub provider_names: Option<Vec<String>>,
}

/// Offline, said apart.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerAway {
    pub never: Option<bool>,
    /// Under Never connected or Offline: Can’t reach This Mac, Since 09:41.
    pub line: Option<String>,
    pub reach: Option<WorkerReachView>,
}

/// What its own check found that stops a task there.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerUnready {
    pub title: String,
    pub body: Option<String>,
    pub command: Option<String>,
    pub checking: Option<bool>,
    pub note: Option<String>,
}

/// A repository of its projects it can't fetch from their code host.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerCantFetch {
    pub repository: String,
    pub host: Option<String>,
    pub problem: String,
    pub sign_in: Option<Vec<String>>,
}

/// One of the workspace's workers, as Computers has it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerWorker {
    pub id: String,
    /// As the person knows it: Linux worker 3f9a2c.
    pub name: String,
    /// What it is, in a line: Linux · arm64 · 8 cores; none while it hasn't said.
    #[serde(default)]
    pub kind: Option<String>,
    pub state: WorkerState,
    #[serde(default)]
    pub tasks: Vec<ComputerTask>,
    /// None for an older release, which runs one at a time.
    #[serde(default)]
    pub at_once: Option<ComputerAtOnce>,
    /// Something of a task is open there, at work or not: it can't be taken out until that closes.
    #[serde(default)]
    pub in_use: Option<bool>,
    #[serde(default)]
    pub memory_free: Option<String>,
    #[serde(default)]
    pub disk_free: Option<String>,
    #[serde(default)]
    pub agents: Vec<ComputerAgent>,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub project_ids: Option<Vec<String>>,
    #[serde(default)]
    pub managed: Option<bool>,
    #[serde(default)]
    pub reachable: Option<bool>,
    #[serde(default)]
    pub stranded: Option<bool>,
    #[serde(default)]
    pub away: Option<ComputerAway>,
    #[serde(default)]
    pub unready: Option<ComputerUnready>,
    #[serde(default)]
    pub cant_fetch: Option<Vec<ComputerCantFetch>>,
    /// The Althar release it runs, where it says.
    #[serde(default)]
    pub release: Option<String>,
    #[serde(default)]
    pub update: Option<WorkerUpdateView>,
}

/// The workspace's workers: whether it takes any, and each it enrolled.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerWorkers {
    pub enabled: bool,
    pub list: Vec<ComputerWorker>,
}

/// A project of the workspace, for a worker's projects to be picked from.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectPick {
    pub id: String,
    pub name: String,
}

/// The workspace, opened out: as a worker's id would open one.
pub const HOME: &str = "workspace";

/// On a workspace in this app: its own command line.
pub const COMMANDS_LISTEN: &str = "althar workers configure --address <private-ip> --ca home-ca.pem --certificate workspace.pem --key workspace.key";
pub const COMMANDS_ENROLL: &str =
    "althar workers enroll --certificate worker.pem --project <project-id>";
pub const COMMANDS_AGENTS: &str = "umask 077; mkdir -p ~/althar-worker/workspaces && printf '%s\\n%s\\t%s\\t%s\\n' ~/althar-worker/workspaces <project-id> codex </path/to/acp-adapter> > ~/althar-worker/agents.conf";
pub const COMMANDS_START: &str = "./althar-worker https://<workspace-name>:6770 <workspace-id> <worker-id> ca.pem client.pem client.key ~/althar-worker/journal --agent-config ~/althar-worker/agents.conf --watch";

/// On a Linux workspace of its own: what differs, run there with althar-host.
pub const HOST_COMMANDS_LISTEN: &str = "althar-host configure-workers --listen-address <private-ip> --worker-ca ca.pem --tls-certificate workspace.pem --tls-key workspace.key && systemctl --user restart althar-host.service";
pub const HOST_COMMANDS_ENROLL: &str = "althar-host enroll-worker --worker-certificate client.pem --project-id <project-id> --json && althar-host status --wait --json";

/// What takes a worker its workspace set up off its computer, run there as its login (apps/worker/src/uninstall.rs).
pub const UNINSTALL: &str = "\"${XDG_DATA_HOME:-$HOME/.local/share}/althar-worker-program/current/althar-worker\" uninstall";

/// What runs a worker's own check now, there, as its service's start runs it (apps/host/src/setup/workerSetup.ts).
pub const CHECK_NOW: &str = "systemctl --user start althar-worker-check.service";

/// Out of reach, out of room, or not ready for a task: said in the danger colour.
fn troubled(state: WorkerState) -> bool {
    matches!(
        state,
        WorkerState::Offline | WorkerState::Full | WorkerState::Unready
    )
}

fn state_name(state: WorkerState) -> &'static str {
    match state {
        WorkerState::Working => "working",
        WorkerState::Free => "free",
        WorkerState::Unready => "unready",
        WorkerState::Full => "full",
        WorkerState::Offline => "offline",
        WorkerState::Updating => "updating",
    }
}

/// The big word of where a worker stands.
fn state_word(state: WorkerState, t: &ComputersText) -> &'static str {
    match state {
        WorkerState::Working | WorkerState::Updating => t.state.working,
        WorkerState::Free => t.state.free,
        WorkerState::Unready => t.state.unready,
        WorkerState::Full => t.state.full,
        WorkerState::Offline => t.state.offline,
    }
}

/// The line under where a worker stands, in the words' own table.
pub(super) fn state_line(worker: &ComputerWorker, t: &ComputersText) -> String {
    let tasks: Vec<WorkerTasksItem> = worker
        .tasks
        .iter()
        .map(|task| WorkerTasksItem { title: &task.title })
        .collect();
    let agents: Vec<WorkerAgentsItem> = worker
        .agents
        .iter()
        .map(|agent| WorkerAgentsItem {
            name: &agent.name,
            signed_in: agent.signed_in,
            started: agent.started,
        })
        .collect();
    let cant_fetch: Option<Vec<WorkerCantFetchItem>> = worker.cant_fetch.as_ref().map(|list| {
        list.iter()
            .map(|one| WorkerCantFetchItem {
                repository: &one.repository,
            })
            .collect()
    });
    t.state_line(&Worker {
        state: state_name(worker.state),
        tasks: &tasks,
        at_once: worker.at_once.map(|at_once| WorkerAtOnce {
            count: f64::from(at_once.count),
        }),
        agents: &agents,
        unready: worker.unready.as_ref().map(|_| ()),
        cant_fetch: cant_fetch.as_deref(),
        stranded: worker.stranded,
    })
}

/// The workers as their update needs them.
pub(super) fn updating(list: &[ComputerWorker]) -> Vec<UpdatingWorker> {
    list.iter()
        .map(|one| UpdatingWorker {
            id: one.id.clone(),
            name: one.name.clone(),
            tasks: one
                .tasks
                .iter()
                .map(|task| WorkerTask {
                    title: task.title.clone(),
                })
                .collect(),
            update: one.update.clone(),
        })
        .collect()
}

/// A computer's head: its round picture, the workspace's in ink and one out of reach in red; its name and a line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Workspace,
    Away,
}

pub(super) fn head(picture: IconName, name: &str, line: &str, tone: Option<Tone>) -> El {
    el(&STYLES, "head")
        .tag("span")
        .child(
            el(&STYLES, "picture")
                .tag("span")
                .attr("aria-hidden", "true")
                .when(tone == Some(Tone::Workspace), |one| {
                    one.class(&STYLES, "pictureWorkspace")
                })
                .when(tone == Some(Tone::Away), |one| {
                    one.class(&STYLES, "pictureAway")
                })
                .glyph(Icon::new(picture).size(16.)),
        )
        .child(
            el(&STYLES, "names")
                .tag("span")
                .child(el(&STYLES, "name").tag("span").text(name.to_string()))
                .child(el(&STYLES, "kindLine").tag("span").text(line.to_string())),
        )
        .child(
            el(&STYLES, "chevron")
                .tag("svg")
                .styling(Icon::new(IconName::Chevron).size(11.)),
        )
}

/// A figure in a worker's glance: its name, then what it is.
fn reading(name: &str, figure: &str) -> El {
    el(&STYLES, "reading")
        .tag("span")
        .child(El::new().tag("span").text(name.to_string()))
        .child(
            el(&STYLES, "readingFigure")
                .tag("span")
                .text(figure.to_string()),
        )
}

/// One fact of a sheet: its label and what it is, as an `El` of the facts' own parent, so `.fact + .fact` reads its sibling.
pub(super) fn fact(label: &str, value: El) -> El {
    el(&TILES, "fact")
        .child(el(&TILES, "factLabel").tag("span").text(label.to_string()))
        .child(el(&TILES, "factValue").child(value))
}

/// What it has free, while it says.
pub(super) fn free(worker: &ComputerWorker, t: &ComputersText) -> Option<(El, String)> {
    if worker.memory_free.is_none() && worker.disk_free.is_none() {
        return None;
    }
    let mut said = Vec::new();
    if let Some(figure) = &worker.memory_free {
        said.push(format!("{} {figure}", t.memory_free));
    }
    if let Some(figure) = &worker.disk_free {
        said.push(format!("{} {figure}", t.disk_free));
    }
    Some((
        el(&STYLES, "readings")
            .tag("span")
            .when_some(worker.memory_free.as_deref(), |one, figure| {
                one.child(reading(t.memory_free, figure))
            })
            .when_some(worker.disk_free.as_deref(), |one, figure| {
                one.child(reading(t.disk_free, figure))
            }),
        said.join(" "),
    ))
}

/// Where a worker stands, big, and a line under it: the task it runs, or what is off.
pub(super) fn standing(worker: &ComputerWorker, t: &ComputersText) -> (El, String) {
    // While its updater runs it takes no task: said big, where Free or At work would be, with its step under it.
    let updating = matches!(worker.update, Some(WorkerUpdateView::Running { .. }));
    let away = (worker.state == WorkerState::Offline)
        .then_some(worker.away.as_ref())
        .flatten();
    let word = if updating {
        words().kit.setup.worker_update.updating
    } else if away.is_some_and(|away| away.never == Some(true)) {
        t.never
    } else {
        state_word(worker.state, t)
    };
    let line = if updating {
        short_update(worker.update.as_ref(), &worker.name).unwrap_or_default()
    } else {
        match away.and_then(|away| away.line.clone()) {
            Some(line) => line,
            None => state_line(worker, t),
        }
    };
    let said = format!("{word} {line}");
    (
        el(&STYLES, "standing")
            .tag("span")
            .child(
                el(&STYLES, "state")
                    .tag("span")
                    .when(!updating && troubled(worker.state), |one| {
                        one.class(&STYLES, "danger")
                    })
                    .text(word),
            )
            .child(el(&STYLES, "line").tag("span").text(line)),
        said,
    )
}

/// How much of its update a module says under a strip that says it already.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Quiet {
    None,
    Offer,
    All,
}

/// Its update, in a line at its module's foot: none while it's on the newest, or Updating says it. Under a strip that
/// says it already, quiet: nothing where the strip is about this worker alone, else only what differs from its offer.
fn release_line(worker: &ComputerWorker, quiet: Quiet) -> Option<(El, String)> {
    let update = worker.update.as_ref()?;
    if matches!(update, WorkerUpdateView::Running { .. }) || quiet == Quiet::All {
        return None;
    }
    if quiet == Quiet::Offer && matches!(update, WorkerUpdateView::Offer { .. }) {
        return None;
    }
    let said = short_update(Some(update), &worker.name)?;
    Some(match update {
        WorkerUpdateView::Failed { .. } => (
            el(&STYLES, "releaseProblem").styling(
                althar_kit::primitives::Problem::new(
                    ElementId::from(SharedString::from(format!("release-{}", worker.id))),
                    said.clone(),
                )
                .size(althar_kit::primitives::ProblemSize::Small),
            ),
            said,
        ),
        _ => {
            let (tone, icon) = match update {
                WorkerUpdateView::Done { .. } => ("ok", IconName::Check),
                WorkerUpdateView::Offer { .. } => ("offer", IconName::Download),
                _ => ("wait", IconName::Clock),
            };
            (
                el(&STYLES, "release")
                    .tag("span")
                    .attr("data-tone", tone)
                    .glyph(Icon::new(icon).size(12.))
                    .text(said.clone()),
                said,
            )
        }
    })
}

/// The kit's module, on the page's paper: a third of the row, or the whole of it.
fn module(
    id: ElementId,
    name: String,
    wide: bool,
    on_click: Option<ClickHandler>,
    children: Vec<El>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (root, pointer) = Pressable {
        on_click,
        ..Pressable::new(id.clone(), name.into(), forced::take(Kind::new("button")))
    }
    .build(window, cx);
    let mut one = el(&CONTROL, "module opens")
        .class(&STYLES, "module")
        .when(!wide, |one| one.class(&STYLES, "third"))
        .tag("button")
        .id(id)
        .pointer(pointer)
        .on(root)
        .observed();
    for child in children {
        one = one.child(child);
    }
    one
}

/// The dashed tile at the end of a grid, which adds one: the web's `AddTile` with its words as children.
fn add_tile(
    id: ElementId,
    name: String,
    words: Vec<El>,
    on_click: Option<ClickHandler>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (root, pointer) = Pressable {
        on_click,
        ..Pressable::new(id.clone(), name.into(), forced::take(Kind::new("button")))
    }
    .build(window, cx);
    el(&TILES, "add")
        .class(&STYLES, "add")
        .tag("button")
        .id(id)
        .pointer(pointer)
        .on(root)
        .observed()
        .child(
            el(&TILES, "addCircle")
                .tag("span")
                .attr("aria-hidden", "true")
                .glyph(Icon::new(IconName::Plus).size(16.)),
        )
        .child(
            // The tile's own, which keeps each line one and cuts it, round the words it is given.
            el(&TILES, "addWords")
                .tag("span")
                .child(el(&STYLES, "addWords").tag("span").children(words)),
        )
}

/// A module's page in the panel: the way back (named `back`), its title, and what it holds.
pub(super) fn detail(
    id: &ElementId,
    // Its title, and what it says beside it.
    (title, aside): (&str, &'static str),
    back: &'static str,
    on_back: Option<Then>,
    children: Vec<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    // Opened out from a module, which went with the focus: it lands on the title, so a screen reader says where it is.
    // Once, as it is first drawn, and only where focus is on nothing.
    let title_focus = focus_handle(&sub(id, "title-focus"), window, cx);
    let opened = window.use_keyed_state(sub(id, "title-shown"), cx, |_, _| false);
    if !*opened.read(cx) {
        opened.update(cx, |opened, _| *opened = true);
        focus_where_lost(&title_focus, window, cx);
    }
    let mut button =
        IconButton::new(sub(id, "back"), IconName::ChevronL, back).size(IconButtonSize::Small);
    if let Some(on_back) = on_back {
        button = button.on_click(move |_, window, cx| on_back(window, cx));
    }
    let mut page = el(&CONTROL, "detail")
        // Its identity across frames, which its growing in is kept by.
        .id(sub(id, "opened"))
        .on(div().id(sub(id, "detail")))
        // Named as the web's motion names it, by its class: it grows in as it opens.
        .finish(|detail| detail.part("detail").into_any_element())
        .child(
            el(&CONTROL, "detailHead")
                .tag("header")
                .on(div()
                    .id(sub(id, "head"))
                    // A header in a section, as a page of the settings is, is the section's and no banner.
                    .when(!crate::setting_parts::in_section(), |head| {
                        head.role(Role::Banner)
                    }))
                .observed()
                .child(el(&CONTROL, "back").styling(button))
                .child(
                    el(&CONTROL, "detailTitle").styling(
                        Heading::new(sub(id, "title"), HeadingLevel::H2, title.to_string())
                            .focus(&title_focus),
                    ),
                )
                .child(el(&CONTROL, "detailAside").tag("span").text(aside)),
        );
    for child in children {
        page = page.element(child);
    }
    page
}

/// What Settings gives Computers, besides what it shows.
#[derive(Clone, Default)]
pub struct ComputerCalls {
    /// Opens a computer out (`Some(id)`, or `HOME`), or back to all of them.
    pub on_open: Option<Open>,
    pub on_add: Option<Then>,
    pub on_cloud: Option<Then>,
    /// Takes a worker out, once the person says so.
    pub on_remove: Option<One>,
    /// Opens a task at work on a worker.
    pub on_task: Option<One>,
    /// Sets how many tasks a worker runs at once; none goes back to its default.
    pub on_at_once: Option<AtOnce>,
    pub on_update: Option<Ids>,
    pub on_cancel_update: Option<One>,
    pub on_update_anyway: Option<Ids>,
    pub on_projects: Option<Picked>,
    pub on_sign_in: Option<Two>,
    pub on_paste: Option<One>,
    pub on_check_sign_in: Option<Then>,
    pub on_cancel_sign_in: Option<Then>,
    pub on_check_worker: Option<One>,
    pub on_open_link: Option<One>,
    pub on_reach: Option<One>,
    /// Why a worker can't be taken out from here, in place of the kit's own words.
    pub kept: Option<String>,
}

/// Settings › Computers: the workspace, its workers and, where it has it, Althar Cloud; a computer opened out in place.
#[derive(IntoElement)]
pub struct Computers {
    id: ElementId,
    workspace: ComputerWorkspace,
    /// None before they are read.
    workers: Option<ComputerWorkers>,
    cloud: Option<CloudUse>,
    /// The computer opened out: the workspace (`HOME`) or a worker, by its id; none for all of them.
    opened: Option<String>,
    can_remove: bool,
    newest: Option<String>,
    all_projects: Vec<ProjectPick>,
    signing_in: Option<WorkerSignInView>,
    workspace_settings: Vec<AnyElement>,
    slots: Option<usize>,
    calls: ComputerCalls,
}

impl Computers {
    pub fn new(
        id: impl Into<ElementId>,
        workspace: ComputerWorkspace,
        workers: Option<ComputerWorkers>,
    ) -> Computers {
        Computers {
            id: id.into(),
            workspace,
            workers,
            cloud: None,
            opened: None,
            can_remove: true,
            newest: None,
            all_projects: Vec::new(),
            signing_in: None,
            workspace_settings: Vec::new(),
            slots: None,
            calls: ComputerCalls::default(),
        }
    }

    /// Althar Cloud's use this month, where the workspace has it: its line under Cloud opens its own page.
    pub fn cloud(mut self, cloud: Option<CloudUse>) -> Computers {
        self.cloud = cloud;
        self
    }

    pub fn opened(mut self, opened: Option<String>) -> Computers {
        self.opened = opened;
        self
    }

    /// Whether this connection may take workers out.
    pub fn can_remove(mut self, can_remove: bool) -> Computers {
        self.can_remove = can_remove;
        self
    }

    /// The newest release published, where it's known.
    pub fn newest(mut self, newest: Option<String>) -> Computers {
        self.newest = newest;
        self
    }

    pub fn all_projects(mut self, all_projects: Vec<ProjectPick>) -> Computers {
        self.all_projects = all_projects;
        self
    }

    pub fn signing_in(mut self, signing_in: Option<WorkerSignInView>) -> Computers {
        self.signing_in = signing_in;
        self
    }

    /// The workspace's own settings, opened out: its Agents at once.
    pub fn workspace_settings(
        mut self,
        settings: impl IntoIterator<Item = AnyElement>,
    ) -> Computers {
        self.workspace_settings = settings.into_iter().collect();
        self
    }

    pub fn slots(mut self, slots: Option<usize>) -> Computers {
        self.slots = slots;
        self
    }

    /// What it does when the person does something.
    pub fn calls(mut self, calls: ComputerCalls) -> Computers {
        self.calls = calls;
        self
    }
}

/// What a workspace's readings say, as its module's name has them.
fn readings_name(load: &LoadGlance, agents: Option<&LoadAgents>) -> String {
    let t = words().kit.chrome.load_peek;
    let mut said = vec![t.cpu.to_string(), t.percent(f64::from(percent(load.cpu)))];
    if load.work.is_some_and(|work| work > 0.) {
        said.push(t.work(f64::from(percent(load.work.unwrap_or(0.)))));
    }
    said.push(t.memory.to_string());
    said.push(t.memory_figure(&load.memory_used, &load.memory_total));
    if load.work_memory.is_some_and(|work| work > 0.) {
        said.push(t.work(f64::from(percent(load.work_memory.unwrap_or(0.)))));
    }
    if let Some(swap) = &load.swap {
        said.push(t.swap.to_string());
        said.push(t.memory_figure(&swap.used, &swap.total));
    }
    if let Some(agents) = agents {
        said.push(t.agents.to_string());
        said.push(t.agents_figure(f64::from(agents.busy), f64::from(agents.configured)));
        if let Some(away) = agents.on_workers.filter(|away| *away > 0) {
            said.push(t.on_workers(f64::from(away)));
        }
        if let Some((at_once, why)) = althar_kit::primitives::fewer_of(agents) {
            said.push(althar_kit::primitives::fewer_words(at_once, why));
        }
        if agents.waiting > 0 {
            said.push(t.waiting(f64::from(agents.waiting)));
        }
    }
    said.join(" ")
}

impl RenderOnce for Computers {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.setup.computers;
        let id = self.id;
        let calls = self.calls;
        let list: Vec<ComputerWorker> = self
            .workers
            .as_ref()
            .map(|workers| workers.list.clone())
            .unwrap_or_default();
        let fleet = fleet_update(&updating(&list));
        // Under the fleet's strip, a module says only what the strip doesn't.
        let quiet = match &fleet {
            None => Quiet::None,
            Some(_) if list.iter().filter(|one| one.update.is_some()).count() == 1 => Quiet::All,
            Some(_) => Quiet::Offer,
        };
        let open = calls.on_open.clone();
        let back: Then = Rc::new({
            let open = open.clone();
            move |window, cx| {
                if let Some(open) = &open {
                    open(None, window, cx);
                }
            }
        });
        let page = el(&STYLES, "computers").id(id.clone());

        if self.opened.as_deref() == Some(HOME) {
            return page.element(WorkspaceSheet::new(
                sub(&id, "workspace-sheet"),
                self.workspace,
                self.workers,
                self.workspace_settings,
                self.slots,
                back,
            ));
        }
        if let Some(worker) = list
            .iter()
            .find(|one| Some(one.id.as_str()) == self.opened.as_deref())
        {
            return page.element(WorkerSheet::new(
                sub(&id, "worker-sheet"),
                worker.clone(),
                self.workspace.name.clone(),
                self.newest,
                self.all_projects,
                self.signing_in
                    .filter(|signing| signing.worker_id == worker.id),
                self.can_remove,
                calls,
                back,
            ));
        }

        let click = |to: Option<String>| -> Option<ClickHandler> {
            let open = open.clone()?;
            Some(Rc::new(move |_, window, cx| {
                open(to.as_deref(), window, cx)
            }))
        };
        let reading_words = t.reading;

        // The workspace.
        let workspace = &self.workspace;
        let home = module(
            sub(&id, "home"),
            match &workspace.load {
                None => format!("{} {} {reading_words}", workspace.name, t.workspace_line),
                Some(load) => format!(
                    "{} {} {}",
                    workspace.name,
                    t.workspace_line,
                    readings_name(load, workspace.agents.as_ref())
                ),
            },
            true,
            click(Some(HOME.to_string())),
            vec![
                head(
                    IconName::House,
                    &workspace.name,
                    t.workspace_line,
                    Some(Tone::Workspace),
                ),
                match &workspace.load {
                    None => El::new().element(el(&STYLES, "line").tag("span").text(reading_words)),
                    Some(load) => El::new().element(
                        LoadReadings::new(sub(&id, "home-readings"), load.clone())
                            .agents(workspace.agents.clone())
                            .slots(self.slots)
                            .along(true),
                    ),
                },
            ],
            window,
            cx,
        );
        let workspace_group = SettingGroup::new(sub(&id, "group-workspace"), t.workspace)
            .class(&STYLES, "group")
            .child(el(&STYLES, "grid").child(home));

        // The workers.
        let mut workers_group =
            SettingGroup::new(sub(&id, "group-workers"), t.workers).class(&STYLES, "group");
        if !list.is_empty()
            && let Some(add) = calls.on_add.clone()
        {
            workers_group = workers_group.action(
                LinkButton::new(sub(&id, "add"), t.add)
                    .on_click(move |_, window, cx| add(window, cx)),
            );
        } else if !list.is_empty() {
            workers_group = workers_group.action(LinkButton::new(sub(&id, "add"), t.add));
        }
        let mut grid = el(&STYLES, "grid");
        if self.workers.is_none() {
            grid = grid.child(el(&STYLES, "line").tag("span").text(t.reading));
        } else if list.is_empty() {
            let on_add = calls.on_add.clone();
            grid = grid.child(add_tile(
                sub(&id, "add-tile"),
                format!("{} {}", t.add, t.add_line),
                vec![
                    El::new().tag("span").text(t.add),
                    el(&STYLES, "addLine").tag("span").text(t.add_line),
                ],
                on_add.map(|on| -> ClickHandler { Rc::new(move |_, window, cx| on(window, cx)) }),
                window,
                cx,
            ));
        } else {
            for one in &list {
                let line = one.kind.clone().unwrap_or_else(|| t.unknown.to_string());
                let (standing, standing_said) = standing(one, &t);
                let free = free(one, &t);
                let release = release_line(one, quiet);
                let name = {
                    let mut said = vec![one.name.clone(), line.clone()];
                    said.push(standing_said);
                    if let Some((_, free_said)) = &free {
                        said.push(free_said.clone());
                    }
                    // What went wrong is an alert of its own, which a name leaves out.
                    if let Some((_, words)) = &release
                        && !matches!(one.update, Some(WorkerUpdateView::Failed { .. }))
                    {
                        said.push(words.clone());
                    }
                    said.join(" ")
                };
                let mut children = vec![
                    head(
                        IconName::Worker,
                        &one.name,
                        &line,
                        (one.state == WorkerState::Offline).then_some(Tone::Away),
                    ),
                    el(&STYLES, "glance")
                        .tag("span")
                        .child(standing)
                        .when_some(free, |glance, (free, _)| glance.child(free)),
                ];
                if let Some((release, _)) = release {
                    children.push(release);
                }
                grid = grid.child(module(
                    sub(&id, format!("worker-{}", one.id)),
                    name,
                    false,
                    click(Some(one.id.clone())),
                    children,
                    window,
                    cx,
                ));
            }
        }
        let mut workers_body = el(&STYLES, "workers");
        if let Some(fleet) = fleet {
            let mut strip = WorkerUpdateStrip::new(sub(&id, "fleet"), fleet);
            if let Some(on) = calls.on_update.clone() {
                strip = strip.on_update(move |ids, window, cx| on(ids, window, cx));
            }
            if let Some(on) = calls.on_cancel_update.clone() {
                strip = strip.on_cancel(move |id, window, cx| on(id, window, cx));
            }
            if let Some(on) = calls.on_update_anyway.clone() {
                strip = strip.on_anyway(move |ids, window, cx| on(ids, window, cx));
            }
            workers_body = workers_body.element(strip);
        }
        let workers_group = workers_group.child(workers_body.child(grid));

        let mut page = page.element(workspace_group).element(workers_group);
        if let (Some(cloud), Some(on_cloud)) = (self.cloud, calls.on_cloud.clone()) {
            page = page.element(
                SettingGroup::new(sub(&id, "group-cloud"), t.cloud)
                    .class(&STYLES, "group")
                    .child(
                        el(&STYLES, "grid").element(
                            CloudLine::new(sub(&id, "cloud"), cloud)
                                .on_click(move |window, cx| on_cloud(window, cx)),
                        ),
                    ),
            );
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;
    use crate::harness::{app, frame, named, nodes, open, painted, press};

    fn worker(id: &str, name: &str, state: &str, update: serde_json::Value) -> ComputerWorker {
        let mut one = json!({
            "id": id, "name": name, "kind": "Linux · x64 · 8 cores", "state": state,
            "tasks": [], "memoryFree": "12.4 GB", "diskFree": "74 GB",
            "agents": [], "projects": [], "release": "0.2.2",
        });
        if !update.is_null() {
            one["update"] = update;
        }
        serde_json::from_value(one).expect("a worker")
    }

    fn names(workers: Vec<ComputerWorker>) -> Vec<String> {
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            Computers::new(
                "computers",
                ComputerWorkspace {
                    name: "This Mac".into(),
                    ..ComputerWorkspace::default()
                },
                Some(ComputerWorkers {
                    enabled: true,
                    list: workers.clone(),
                }),
            )
            .newest(Some("0.3.0".into()))
            .into_any_element()
        });
        frame(cx);
        nodes(cx)
            .iter()
            .filter_map(|found| found.node.label().map(str::to_string))
            .collect()
    }

    #[test]
    fn leads_workers_with_the_fleets_update_each_module_saying_only_what_differs_from_it() {
        let found = names(vec![
            worker(
                "wrk_a",
                "Linux worker 98b21d",
                "free",
                json!({ "state": "offer", "to": "0.3.0" }),
            ),
            worker(
                "wrk_b",
                "Linux worker 3c3f9a",
                "free",
                json!({ "state": "afterTask", "to": "0.3.0" }),
            ),
            worker("wrk_up", "up-to-date", "free", serde_json::Value::Null),
        ]);
        assert!(
            found
                .iter()
                .any(|name| name == "Linux worker 98b21d can update to 0.3.0"),
            "{found:?}"
        );
        // The module of the one offered doesn't say it again; the one waiting says so.
        assert!(
            !found
                .iter()
                .any(|name| name.contains("Can update to 0.3.0"))
        );
        assert!(
            found
                .iter()
                .any(|name| name.contains("Updates once it’s free"))
        );
    }

    #[test]
    fn says_updating_where_free_would_be_while_its_updater_runs() {
        let found = names(vec![worker(
            "wrk_a",
            "Linux worker 98b21d",
            "free",
            json!({ "state": "running", "to": "0.3.0", "step": "starting" }),
        )]);
        let module = found
            .iter()
            .find(|name| name.starts_with("Linux worker 98b21d Linux"))
            .expect("its module");
        assert!(module.contains("Updating"), "{module}");
        assert!(!module.contains("Free"), "{module}");
    }

    #[test]
    fn says_updating_where_free_would_be_and_its_release_beside_the_newest_opened_out() {
        let mut app = app();
        let updating = worker(
            "wrk_a",
            "Linux worker 98b21d",
            "free",
            json!({ "state": "running", "to": "0.3.0", "step": "starting" }),
        );
        let cx = open(&mut app, move |_, _| {
            Computers::new(
                "computers",
                ComputerWorkspace {
                    name: "This Mac".into(),
                    ..ComputerWorkspace::default()
                },
                Some(ComputerWorkers {
                    enabled: true,
                    list: vec![updating.clone()],
                }),
            )
            .opened(Some("wrk_a".into()))
            .newest(Some("0.3.0".into()))
            .into_any_element()
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1600.)));
        let said = painted(cx);
        assert!(said.contains("Updating"), "{said}");
        assert!(!said.contains("Free "), "{said}");
        assert!(said.contains("0.2.2"), "{said}");
        assert!(said.contains("0.3.0 is out"), "{said}");
    }

    #[test]
    fn asks_the_fleets_update_from_the_strip_at_the_head_of_workers() {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let heard = asked.clone();
        let mut app = app();
        let offered = worker(
            "wrk_a",
            "Linux worker 98b21d",
            "free",
            json!({ "state": "offer", "to": "0.3.0" }),
        );
        let cx = open(&mut app, move |_, _| {
            let heard = heard.clone();
            Computers::new(
                "computers",
                ComputerWorkspace {
                    name: "This Mac".into(),
                    ..ComputerWorkspace::default()
                },
                Some(ComputerWorkers {
                    enabled: true,
                    list: vec![offered.clone()],
                }),
            )
            .calls(ComputerCalls {
                on_update: Some(Rc::new(move |ids, _, _| {
                    heard.borrow_mut().push(ids.to_vec())
                })),
                ..ComputerCalls::default()
            })
            .into_any_element()
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1600.)));
        frame(cx);
        assert!(named(cx, Role::Region, "Linux worker 98b21d can update to 0.3.0").is_some());
        press("Update", cx);
        assert_eq!(*asked.borrow(), [vec!["wrk_a".to_string()]]);
    }
}
