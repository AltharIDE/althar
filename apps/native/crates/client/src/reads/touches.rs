//! What a change touches (the contract's `sync/touches.ts`, docs/plans/sync.md, 0.2): the places on a client's screens
//! a change on the feed can move, from its kind, its record and where it is. The feed reads again what a change
//! touches by this one rule, rather than a map of its own kept by hand. A place of a project names it; one with no
//! project is every project's. A kind this client doesn't know touches nothing it shows.

/// A change as the feed says it: what it is of, and the project and thread it is in, where it is in one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touching {
    pub aggregate_type: String,
    pub aggregate_id: String,
    pub project_id: Option<String>,
    pub thread_id: Option<String>,
}

impl Touching {
    pub fn new(
        aggregate_type: &str,
        aggregate_id: &str,
        thread_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Touching {
        Touching {
            aggregate_type: aggregate_type.to_owned(),
            aggregate_id: aggregate_id.to_owned(),
            project_id: project_id.map(str::to_owned),
            thread_id: thread_id.map(str::to_owned),
        }
    }
}

/// A place on a client's screens a change can move. A project of none is every project's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Home,
    Projects,
    Board(String),
    Coordinator(Option<String>),
    Thread(String),
    Threads(String),
    Connections,
    Repositories(Option<String>),
    Tracker(Option<String>),
    Rules(Option<String>),
    Notes(String),
    Automations(String),
    /// An automation's own page; none, every one of the project's, as a run names its occurrence.
    Automation {
        project_id: String,
        automation_id: Option<String>,
    },
    Canvases(String),
    Canvas(String),
    Artifacts(String),
    Skills,
    AgentTools,
    Settings,
    SettingChanges,
    Instructions,
    Agents,
    Models,
    Presets,
    Devices,
    Folders,
    Pulse(String),
}

/// A place's kind, as `Place['place']` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Threads,
    Devices,
}

impl Place {
    pub fn kind_is(&self, kind: PlaceKind) -> bool {
        match kind {
            PlaceKind::Threads => matches!(self, Place::Threads(_)),
            PlaceKind::Devices => matches!(self, Place::Devices),
        }
    }
}

const BOARD: [&str; 2] = ["card", "project"];
const PROJECTS: [&str; 8] = [
    "project",
    "policy",
    "card",
    "task",
    "run",
    "provider_session",
    "turn_delivery",
    "attention_request",
];
const REPOSITORIES: [&str; 2] = ["project", "task"];
const CONNECTIONS: [&str; 2] = ["connection", "project"];
const CARDS: [&str; 7] = [
    "card",
    "provider_session",
    "attention_request",
    "task_plan",
    "run",
    "task",
    "folder",
];
const AUTOMATIONS: [&str; 3] = ["automation", "automation_occurrence", "attention_request"];

/// The places a change can move, each once, in the order the rule gives them.
pub fn touches(change: &Touching) -> Vec<Place> {
    let kind = change.aggregate_type.as_str();
    let id = change.aggregate_id.as_str();
    let mut places: Vec<Place> = Vec::new();
    let mut of = |place: Place| {
        if !places.contains(&place) {
            places.push(place);
        }
    };
    if PROJECTS.contains(&kind) {
        of(Place::Projects);
    }
    // What moves Home: what moves a board, and a permission its rules answered.
    if BOARD.contains(&kind) || kind == "decision" {
        of(Place::Home);
    }
    if CONNECTIONS.contains(&kind) {
        of(Place::Connections);
    }
    if kind == "skill" {
        of(Place::Skills);
    }
    if kind == "skill" || (kind == "setting" && id == "settings:agentTools") {
        of(Place::AgentTools);
    }
    if kind == "connection" {
        of(Place::Repositories(None));
        of(Place::Tracker(None));
        of(Place::Coordinator(None));
    }
    if kind == "setting" {
        of(Place::Settings);
        of(Place::Skills);
        of(Place::SettingChanges);
        of(Place::Rules(None));
        of(Place::Repositories(None));
        of(Place::Tracker(None));
        of(Place::Instructions);
        if id.starts_with("acp-catalog:") {
            of(Place::Agents);
        }
    }
    if kind == "model_preference" {
        of(Place::Models);
    }
    if kind == "preset" {
        of(Place::Presets);
    }
    if kind == "client_device" {
        of(Place::Devices);
    }
    if kind == "folder" || kind == "task" {
        of(Place::Folders);
    }
    if let Some(thread_id) = &change.thread_id {
        of(Place::Thread(thread_id.clone()));
    }
    if let Some(project) = &change.project_id {
        let project = project.as_str();
        let owned = || project.to_owned();
        if BOARD.contains(&kind) {
            of(Place::Board(owned()));
        }
        if kind == "card" {
            of(Place::Pulse(owned()));
        }
        if REPOSITORIES.contains(&kind) {
            of(Place::Repositories(Some(owned())));
        }
        if kind == "project" {
            of(Place::Tracker(Some(owned())));
        }
        if kind == "policy" {
            of(Place::Rules(Some(owned())));
        }
        if kind == "project_note" {
            of(Place::Notes(owned()));
        }
        if AUTOMATIONS.contains(&kind) {
            of(Place::Automations(owned()));
            of(Place::Automation {
                project_id: owned(),
                automation_id: (kind == "automation").then(|| id.to_owned()),
            });
        }
        if kind == "canvas" || kind == "task" {
            of(Place::Canvases(owned()));
        }
        if kind == "canvas" {
            of(Place::Canvas(id.to_owned()));
        }
        if kind == "canvas" || CARDS.contains(&kind) {
            of(Place::Artifacts(owned()));
        }
        if CARDS.contains(&kind) || AUTOMATIONS.contains(&kind) || kind == "project" {
            of(Place::Coordinator(Some(owned())));
        }
        if kind == "project" || kind == "policy" {
            of(Place::Threads(owned()));
        }
    }
    places
}

/// Whether a change moves a place of this kind, anywhere.
pub fn touches_any(change: &Touching, kind: PlaceKind) -> bool {
    touches(change).iter().any(|place| place.kind_is(kind))
}
