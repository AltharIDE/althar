//! The runtime's API layer (packages/runtime/src/api; docs/plans/native/runtime.md, 1.2 and 1.6): the calls this runtime
//! serves, by area, each reading through the layers below ([`Services`]); the one place a failure becomes the contract's
//! error ([`errors`]); and the router ([`router`]), which gives a call to its handler, or refuses one not served yet.

mod accounts;
mod agent_words;
mod approvals;
pub mod attention;
mod automations;
mod change_words;
mod changes;
mod cloud;
mod commanded;
pub mod commands;
pub mod confirmed;
mod connection_words;
mod connections;
mod devices;
mod drafts;
mod elsewhere;
pub mod errors;
mod folders;
mod git_words;
mod goals;
mod home;
mod keeps;
mod launches;
mod live_lane;
mod marks;
mod models;
mod places;
mod plans;
mod presets;
mod previews;
mod projects;
mod reach_words;
mod receipts;
mod repositories;
pub mod router;
mod rules;
mod runs;
mod search;
mod sending;
mod session_words;
mod sessions;
mod settings;
mod skills;
mod starting;
mod stuck;
mod task_folders;
mod tasks;
mod teams;
mod terminals;
mod threads;
mod tool_words;
mod tools;
mod work_words;
mod workers;
mod workspace;

use std::path::PathBuf;
use std::sync::Arc;

use althar_kit::background::{AfterOpen, Background, KeyedLock, Scope};
use althar_protocol::Caller;
use althar_record::Ledger;
use althar_rt_coordinator::canvases::saves::CanvasSaves;
use althar_rt_coordinator::drafting::Drafting;
use althar_rt_coordinator::helpers::Helpers;
use althar_rt_coordinator::moving::Moves;
use althar_rt_coordinator::saying::Coordinator;
use althar_rt_coordinator::settings::Settings;
use althar_rt_place::agents::services::AgentServices;
use althar_rt_place::cloud::CloudAccount;
use althar_rt_place::connections::Connections;
use althar_rt_place::connections::fetches::Fetches;
use althar_rt_place::going::Going;
use althar_rt_place::launches::Launches;
use althar_rt_place::launches::terminals::Terminals;
use althar_rt_place::policy::permissions::Permissions;
use althar_rt_place::policy::questions::Questions;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::projects::Projects;
use althar_rt_place::projects::found::HomeFolders;
use althar_rt_place::projects::grants::Grants;
use althar_rt_place::projects::tasks::Tasks;
use althar_rt_place::setups::Setups;
use althar_rt_place::workers::snapshots::Snapshots;
use althar_rt_place::worktrees::bring_back::Folders;
use althar_rt_reach::approvals::approvers::Approvers;
use althar_rt_reach::approvals::challenges::ApprovalChallenges;
use althar_rt_reach::identities::ClientIdentities;
use althar_rt_reach::pairings::DevicePairings;
use althar_rt_reach::relay::reaches::RelayReaches;
use althar_rt_read::load::MachineLoad;
use althar_rt_read::storage_sizes::StorageSizes;
use althar_rt_read::workers::WorkerLists;
use althar_rt_read::{Connection, Queries, Reading};
use althar_rt_sessions::sessions::Sessions;
use althar_rt_store::failures::Failures;
use althar_rt_store::presence::Presence;
use althar_rt_store::{Lane, Live, ReadError};
use althar_rt_workers::execution::Execution;
use althar_rt_workflow::automations::running::Automations;
use althar_rt_workflow::busy::Busy;
use althar_rt_workflow::changes::Changes;
use althar_rt_workflow::chats::Chats;
use althar_rt_workflow::drafts::Drafts;
use althar_rt_workflow::elsewhere::Elsewhere;
use althar_rt_workflow::folders::Cleanup;
use althar_rt_workflow::line::MergeLine;
use althar_rt_workflow::plans::Plans;
use althar_rt_workflow::reviews::after_merge::MergeReviews;
use althar_rt_workflow::reviews::of_others::Reviews;
use althar_rt_workflow::runs::Runs;
use althar_rt_workflow::runs::checkouts::Checkouts;
use althar_wire::server::Answered;
use futures_util::future::BoxFuture;
use tokio::sync::watch;

pub use commands::ApiCommands;
pub use previews::PreviewSockets;
pub use router::Api;

/// The folders of this computer a call may name, each by the grant the person's choice of it made.
pub struct GrantedFolders {
    pub grants: Grants,
    /// Those the workspace offers a window that isn't on its computer.
    pub home: HomeFolders,
    /// The person's own folder, too wide to be a project.
    pub person_home: PathBuf,
}

impl GrantedFolders {
    /// None granted yet, for the person whose own folder is `person_home`.
    pub fn new(person_home: PathBuf) -> Self {
        let grants = Grants::default();
        Self {
            home: HomeFolders::new(grants.clone(), person_home.clone()),
            grants,
            person_home,
        }
    }
}

/// Opens a terminal of the person's that runs a line, and says whether it did.
pub type OpenTerminal = Arc<dyn Fn(String) -> BoxFuture<'static, bool> + Send + Sync>;

/// An editor on this computer that a task's files open in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Editor {
    pub id: &'static str,
    pub name: &'static str,
}

/// What an editor opens on: a folder, then a file in it, by their whole paths, and the file's line.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenAt {
    pub folder: String,
    pub file: Option<String>,
    pub line: Option<f64>,
}

/// The editors on this computer, and the system's file manager, which is always there and isn't among those found.
pub trait Editors: Send + Sync + 'static {
    /// Those found, in the order they are offered.
    fn found(&self) -> BoxFuture<'static, Vec<Editor>>;
    /// Opens a place in an editor, by its id, or in the file manager, or a file in the app its kind has (`app`); whether it
    /// opened.
    fn open(&self, editor: String, at: OpenAt) -> BoxFuture<'static, bool>;
}

/// What the handlers answer from. One a runtime, behind an `Arc`.
pub struct Services {
    /// What failed that nobody expected, which the app is told.
    pub failures: Failures,
    /// Whether the app asked for the log of what is late: a call that took long says so there.
    pub says_late: bool,
    pub queries: Queries,
    /// The window's first screen shown: what a call may wait for before it does work nobody sees yet.
    pub after_open: AfterOpen,
    /// What every command writes through.
    pub ledger: Ledger,
    /// Each command's receipt, and those under way.
    pub commands: Arc<ApiCommands>,
    /// Every session's requests for leave, and what of them waits on the person.
    pub permissions: Permissions,
    /// What agents ask the person.
    pub questions: Questions,
    /// The agents at work, and what is said to them.
    pub sessions: Sessions,
    /// The projects' coordinators, which start as they are spoken to.
    pub coordinator: Coordinator,
    /// What they are drafting now, which the person may hold.
    pub drafting: Drafting,
    /// The canvases saved in repositories, as they go up.
    pub canvas_saves: CanvasSaves,
    /// The projects' rules, as they stand.
    pub policies: Policies,
    /// The projects, as what they are made of is read with git and changed.
    pub projects: Projects,
    /// What makes the projects' tasks, each with its worktrees.
    pub tasks: Arc<Tasks>,
    /// The places agents take on this computer, and what waits for them.
    pub busy: Busy,
    /// The tasks' plans, until each begins.
    pub plans: Plans,
    /// What other tools left on this computer, looked at and brought in.
    /// The agents tasks' leads start beside them.
    pub helpers: Helpers,
    pub elsewhere: Elsewhere,
    /// The automations, as they start work by themselves.
    pub automations: Automations,
    /// The runs of plans, as they go on.
    pub runs: Runs,
    /// What is done to a task as a whole, from the coordinator's card.
    pub moves: Moves,
    /// The settings, as an agent changes them and the person answers.
    pub settings: Settings,
    /// Where the tasks work, as it changes, and with it their course as the person steers it.
    pub checkouts: Checkouts,
    /// The tasks' folders, as they come back to be opened.
    pub task_folders: Arc<Folders>,
    /// The tasks' folders set up, as one comes back.
    pub setups: Setups,
    /// Finished tasks' folders, removed to free the disk.
    pub cleanup: Cleanup,
    /// What Althar's places take on disk; none where it isn't told where its logs are.
    pub storage: Option<StorageSizes>,
    /// Where the person's chats with no project go.
    pub chats: Chats,
    /// The tasks' changes on their code hosts, listened to.
    pub changes: Changes,
    /// The reviews of what merged with none.
    pub merge_reviews: MergeReviews,
    /// The reviews of others' pull requests.
    pub reviews: Reviews,
    /// What agents drafted that goes outside on the person's word.
    pub drafts: Drafts,
    /// Merges the person asked for, each waiting for its checks and its turn.
    pub merge_line: MergeLine,
    /// The person's connections to code hosts and trackers.
    pub connections: Connections,
    /// The workspace's workers, whether or not it takes any yet.
    pub workers: Execution,
    /// Them as its windows list them.
    pub worker_lists: WorkerLists,
    /// Copies of tasks' folders on them, for a device to download.
    pub snapshots: Snapshots,
    /// The devices that may reach the workspace, each checked again before every call it makes.
    pub identities: ClientIdentities,
    /// The codes that pair one, and where phones reach the workspace.
    pub pairings: DevicePairings,
    /// The phones that may approve, and the challenges they approve calls by.
    pub approvers: Approvers,
    pub approvals: ApprovalChallenges,
    /// What needs the person, as the app's notifications and its badge say it.
    pub nudges: attention::Nudges,
    /// The person's Althar account, in Althar Cloud.
    pub cloud: CloudAccount,
    /// How it is reached from anywhere, through Althar's relay.
    pub relay: RelayReaches,
    /// The folders granted this launch.
    pub folders: GrantedFolders,
    /// What the person's work runs on this computer, told as what it runs for goes.
    pub going: Arc<dyn Going>,
    /// What the person runs of their projects, as it goes on.
    pub launches: Launches,
    /// How hard this computer works, and Althar's part of it.
    pub load: MachineLoad,
    /// The person's own terminals.
    pub terminals: Terminals,
    /// The connections windows keep open to what runs on workers serve.
    pub previews: PreviewSockets,
    /// What is fetched from the repositories' hosts, and what there is there to run.
    pub fetches: Fetches,
    /// The agents: their programs, the person's accounts of each, and the models they offer.
    pub agents: AgentServices,
    /// Where the app can open one here.
    pub open_terminal: Option<OpenTerminal>,
    /// What a task's files open in.
    pub editors: Option<Arc<dyn Editors>>,
    /// What happens now, told as it does, to whoever listens.
    pub live: Live,
    /// Who is here, and what each looks at.
    pub presence: Presence,
    /// Each client's saying where it is, one at a time, by its connection.
    pub saying_presence: KeyedLock,
    /// Starts the watches' loops, by name.
    pub background: Background,
    /// Where they run, each until its watch ends.
    pub watches: Scope,
    /// Moved each time the feed grows by what this runtime writes, so a watch reads it at once.
    pub grown: watch::Receiver<u64>,
}

/// The reader a call's reads go to: the background's where its request says nobody waits on it.
pub(crate) fn lane(caller: &Caller) -> Lane {
    if caller.background {
        Lane::Background
    } else {
        Lane::Interactive
    }
}

/// A handler's own hold of what it answers from and who asks.
pub(crate) type Asked<P> = (Arc<Services>, Arc<Caller>, P);

/// Answers a call from one read, given what it takes, on its caller's lane.
pub(crate) async fn read<P: Send + 'static, T: Send + 'static>(
    tag: &'static str,
    (services, caller, payload): Asked<P>,
    read: impl FnOnce(&Connection, &Reading, &P) -> Result<T, ReadError> + Send + 'static,
) -> Answered<T> {
    let lane = lane(&caller);
    let read = services.queries.read(lane, move |connection, reading| {
        read(connection, reading, &payload)
    });
    read.await.map_err(errors::read_failed(tag))
}
