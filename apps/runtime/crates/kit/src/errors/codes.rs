// Written by packages/runtime/scripts/rustErrors.ts from packages/contracts/src/versions/errorCodes.ts and
// packages/runtime/src/kit/errors/errorCodes.ts. Don't edit it: run the script.
//! The codes of the errors the runtime tells a client of, as the contract has them, and the runtime's tables of them.

use serde::{Deserialize, Serialize};

use super::json::{number, present, some_number};

/// What went wrong, as a code (docs/plans/refactor.md, 3.6). An ApiError says it twice: by `reason`, the runtime's
/// tag for it, and `message`, its words, which a client already released reads and shows as they are; and by `code`, a
/// stable name with the facts its words need, which a client of this release says in its own words (words/errorWords.ts),
/// so what it shows is its own release's, whatever release its workspace is. Each code is a struct told apart by `_tag`.
/// The set is open: a code a newer workspace adds reads as `Unknown`, and a fact of a known code that a client doesn't
/// know (a why) as `unknown`; a client says either by the workspace's message. A code that doesn't read at all, as one
/// whose facts are of another shape, reads as `Unknown` too: it costs a client the code's words, never the error.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "_tag")]
// A code is made once and sent, never kept in bulk, so that one has more facts than another is no matter.
#[allow(clippy::large_enum_variant)]
pub enum ErrorCode {
    /// A client and a workspace of different major versions: the one the workspace serves (`runtimeVersion`), and the one the
    /// client said it speaks, left out where it said none. The same where the client refuses its workspace as it connects.
    /// Read by clients of every major version, as they refuse each other, so its fields stay as they are, whatever
    /// `API_VERSION` says: changed, a client of another major would say it by the workspace's message, not its own words.
    ApiVersionMismatch {
        #[serde(rename = "runtimeVersion")]
        runtime_version: i64,
        #[serde(rename = "clientVersion")]
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        client_version: Option<i64>,
    },
    /// A call the client's workspace doesn't have, being of an older release: refused by the client before it went.
    WorkspaceLacks { call: String },
    /// A call a window on another computer doesn't make on its workspace: refused by the window before it went, or, where
    /// the window is the person's paired one, by the workspace, for a call that is its computer's own (`here`).
    WorkspaceKeeps { call: String },
    /// A call that needs the person's own window: one a socket may not make (`socket`), or a tracker a socket set up,
    /// whose links to projects stay with the person (`trackers`).
    PersonRequired { why: PersonRequiredWhy },
    /// A call only some of the person's clients make: pairing and removing devices, only their own clients (`admin`);
    /// setting a goal (`goals`), which a workspace before 1 Dec 2026 took only from a client that gives the person's word, and
    /// one since takes from any client of theirs, a socket too, but not from a connection of its own; and turning a
    /// workspace's listener for phones on or off where its host sets it (`network`).
    Forbidden { why: ForbiddenWhy },
    /// Something the call named isn't there any more: what it is, left out where the interface has no word for it; and,
    /// for a task's file or a terminal, its path or its id (`name`).
    NotFound {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        what: Option<Gone>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// `TaskRefused`: why, as `TaskRefusal` says it.
    TaskRefused { why: TaskRefusal },
    /// `ShipRefused`: why, as `ShipRefusal` says it.
    ShipRefused { why: ShipRefusal },
    /// A task's branch that can't merge here: why; the branch it would merge into, left out for the default branch; the
    /// files in the way, by their path in the repository; and where none are named, what the runtime said it was about
    /// (a file, a submodule, a branch). One of its pull requests that goes into another branch on its host (`astray`, that
    /// branch its `detail`) is named (`change`: PR #12).
    CantMerge {
        why: MergeRefusal,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        into: Option<String>,
        files: Vec<String>,
        detail: String,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        change: Option<String>,
    },
    /// A task's work on its worker that didn't reach its code host, so nothing of it ships, merges or is pushed, nor its
    /// folder removed, on the workspace's copy behind it: why, the worker by its name, and what git said there (`said`), the
    /// host's own words where it refused.
    NotInWorkspace {
        why: NotInWorkspaceWhy,
        name: String,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// A pull request with nothing to open: why, and the files it concerns, by their paths (`paths`), which this
    /// release's words list; and as a workspace of the release before listed them in words (`files`: a.ts, b.ts and 3 more),
    /// which a client of that release says, kept for it. For one whose folder is on another branch than its own
    /// (`elsewhere`), its branch, and the one the folder is on, left out where it is on none.
    NoChangeToOpen {
        why: OpenRefusal,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        files: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        paths: Option<Vec<String>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        on: Option<String>,
    },
    /// What the person saw moved on before their press: the task's branch, its folder, or, left out, its pull request.
    ChangedSinceSeen {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        what: Option<ChangedSinceSeenWhat>,
    },
    /// What the person posted, filed, turned on or ran that changed since the revision their window showed them: a review
    /// draft (`review`), an issue draft (`issue`) or an automation the coordinator changed (`automation`). Nothing went: their
    /// window shows it as it is now, for them to press again.
    DraftChanged { what: DraftChangedWhat },
    /// A task's folder that wasn't made, or put back, as the disk it goes on hasn't the room for it: what is free there,
    /// and about what the folder needs with room to set it up and work in it, in bytes.
    NoRoom {
        #[serde(serialize_with = "number")]
        free: f64,
        #[serde(serialize_with = "number")]
        needed: f64,
    },
    /// An agent is at work on the task already.
    SessionRunning,
    /// The task has no agent at work to stop or tell.
    NoSession,
    /// Nothing failed, and no connection was lost, to try again.
    RetryRefused,
    /// The coordinator's view has nothing in it to clear.
    NothingToClear,
    /// The message reached the agent before it could be taken back.
    AlreadyDelivered,
    /// The call was answered already, or withdrawn.
    AttentionClosed,
    /// An answer that leaves one of its questions unanswered.
    QuestionUnanswered,
    /// An always answer by a scope the call didn't offer.
    AlwaysNotOffered,
    /// Waiting for a usage limit's reset, where the agent didn't say when it resets.
    NothingToWaitFor,
    /// Handing over a step that isn't waiting for its usage limit any more.
    NotHeld,
    /// The project's rules changed since the change was read, which would lose the other.
    RulesChanged,
    /// A folder opened as a project that isn't in a git repository: its path.
    NotARepository { path: String },
    /// A folder Althar won't make a project's repository of: why, the folder by its name, and, where it says so, the folder
    /// it is in (`in`, for one taken), how many files it has (`count`) and the repositories inside it (`names`).
    FolderRefused {
        why: FolderRefusal,
        folder: String,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        r#in: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(serialize_with = "some_number")]
        count: Option<f64>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        names: Option<Vec<String>>,
    },
    /// A repository that couldn't be cloned: why, the repository as its host names it, and the host by name (none for an address that isn't one).
    CloneRefused {
        why: CloneRefusal,
        remote: String,
        host: String,
    },
    /// A project's repository that couldn't be put on a host: why, the repository there, and the host by name, where its words name it.
    PublishRefused {
        why: PublishRefusal,
        remote: String,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        host: Option<String>,
    },
    /// A new repository that can't be made where asked: a folder of its `name` is there, in the folder named `in`; or the project has no name for it.
    RepositoryRefused {
        why: RepositoryRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        r#in: Option<String>,
    },
    /// A task in a project of several repositories that names none, or ones it doesn't have (`unknown`): the ones it has.
    RepositoriesNeeded {
        unknown: Vec<String>,
        choices: Vec<String>,
    },
    /// A branch to work toward that a repository has neither on its remote nor here.
    BranchNotFound { repository: String, branch: String },
    /// `ProjectRefused`: why, as `ProjectRefusal` says it.
    ProjectRefused { why: ProjectRefusal },
    /// An agent the workspace has none of, by the id asked for.
    UnknownAgent {
        #[serde(rename = "agentId")]
        agent_id: String,
    },
    /// A document the window asked for that isn't shown: not markdown, outside the task's worktrees, or too large.
    DocumentRefused { why: DocumentRefusedWhy },
    /// A table the window asked for that isn't shown: not a CSV or TSV, outside the task's worktrees, too large, or one
    /// that doesn't read as a table, from the line its row starts on (`line`).
    TableRefused {
        why: TableRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<i64>,
    },
    /// An image sent with a message that isn't sent: why, and its name, where it had one.
    ImageRefused {
        why: ImageRefusal,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A file or folder sent with a message that isn't sent: why, and its name, where Althar knows it.
    FileRefused {
        why: FileRefusal,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A note that isn't kept: no words, too many, or the project's notes full; `most` is the workspace's limit for either.
    NoteRefused {
        why: NoteRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        most: Option<i64>,
    },
    /// A service Althar isn't connected to, by its name, where Althar knows it.
    NotConnected {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        service: Option<String>,
    },
    /// A link given for an issue that is to something else: what, in its host's words (pull request, merge request).
    NotAnIssue { what: String },
    /// A command-line tool that isn't signed in to a host on the workspace's computer: which, its workspace says, naming its computer.
    CliSignedOut,
    /// A command-line tool that didn't say in time whether it is signed in.
    CliUnanswered { tool: String },
    /// An address a command-line tool's sign-in isn't given to.
    CliElsewhere { tool: String, address: String },
    /// A token of another account than the one asked for: whose it is (`login`), and whose was asked for.
    OtherAccount { login: String, expected: String },
    /// What a code host or tracker said no to: why, the service by name (The service, where Althar doesn't know it), and,
    /// for a refusal its words quote (`forbidden`, `rejected`), the last line of what it said.
    ConnectorFailed {
        why: HostRefusal,
        service: String,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// A push its remote didn't take: why; the branch it follows (origin/main); what the remote said, for one it refused, or
    /// the files it held back, for protected ones; the host by name, where Althar knows it; and the switches that would let
    /// protected files go. Each as its words show it, with no secret in it.
    PushRefused {
        why: PushRefusal,
        remote: String,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        said: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        needs: Option<Vec<RepositorySwitch>>,
    },
    /// A git command that failed: what git said only the workspace has, which its message says.
    GitFailed,
    /// The workspace's computer has no git to run, and the system it runs (`on`), by which it gets one.
    GitMissing { on: GitSystem },
    /// An account not signed out: still there (`staying`), with the command that signs it out (`line`); or about to be
    /// removed, which its workspace says, naming its computer.
    SignOutFailed {
        staying: bool,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<String>,
    },
    /// `AccountRefused`: why, as `AccountRefusal` says it.
    AccountRefused { why: AccountRefusal },
    /// An outward action whose earlier answer was lost, which doing again could do twice.
    OutwardUncertain,
    /// An issue draft that can't change now: filed, discarded or being filed, or, left out, otherwise.
    DraftClosed {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        state: Option<DraftClosedState>,
    },
    /// An issue with no title.
    DraftUntitled,
    /// Changes to issues that can't change now: applied, discarded or being applied, or, left out, otherwise.
    ChangesClosed {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        state: Option<ChangesClosedState>,
    },
    /// A review draft that can't change now: posted, discarded or being posted, or, left out, otherwise.
    ReviewDraftClosed {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        state: Option<ReviewDraftClosedState>,
    },
    /// What a review draft lacks to be kept or posted.
    ReviewDraftIncomplete {
        missing: ReviewDraftIncompleteMissing,
    },
    /// An allow rule for a command on another of the rules' lists: the command or its start (`exact`), and which list.
    RuleOnAnotherList {
        pattern: String,
        exact: bool,
        list: RuleOnAnotherListList,
    },
    /// A record of Althar's own made twice by one id, for two different things.
    CommandIdReused,
    /// An option an agent doesn't offer: the value asked for.
    OptionUnavailable { value: String },
    /// A lead still on its last turn.
    TurnInProgress,
    /// The coordinator's agent, not signed in: by its name.
    CoordinatorUnavailable { name: String },
    /// The workspace's profile, in use by another copy of Althar.
    DatabaseInUse,
    /// Not saved: the disk the workspace keeps its record on has no room left.
    DiskFull,
    /// A saved place in the workspace's history a client can't go on from: unconfirmed, the history moved while it was read,
    /// another workspace's or a newer database's (`elsewhere`), not the history's now (`mismatch`), or older than it keeps.
    /// A watch says it of one log as an event, and goes on with the others; it fails whole only for another workspace's places.
    SnapshotRequired { why: SnapshotRequiredWhy },
    /// An action that failed in a way the workspace has no other words for.
    RequestFailed,
    /// A connection to the workspace that closed under a call: refused by the client's own end of it.
    ConnectionClosed,
    /// An action's receipt that refuses it: its outcome unknown after the workspace stopped, not recorded, its command id not
    /// one (`bad_id`) or used before for another, the action unencodable, or too many under way from the device.
    CommandRefused { why: CommandRefusedWhy },
    /// A device or connection the workspace turns away: it couldn't authenticate (a connection's, `connection_unauthenticated`),
    /// it was revoked, its key is another device's, there are too many, it isn't registered (a connection that isn't,
    /// `not_a_connection`), the workspace couldn't read its devices, or the list asked for isn't one (`bad_request`).
    DeviceRefused { why: DeviceRefusedWhy },
    /// A connection the workspace refused, or its private connection it couldn't open (`no_socket`).
    ConnectionRefused { why: ConnectionRefusedWhy },
    /// Phones not let in or shut out as asked: the switch, or the certificate phones check, not saved; the port taken,
    /// which its workspace says, naming its computer; or shut out but not saved, so they'd be let in again at a restart.
    PhonesRefused { why: PhonesRefusedWhy },
    /// Reach this computer from anywhere not changed as asked: the switch, or this computer's relay key, not saved.
    RelayRefused { why: RelayRefusedWhy },
    /// A pairing code that won't do: invalid, expired or used; too many active; or phones can't reach the workspace yet.
    PairingRefused { why: PairingRefusedWhy },
    /// An approval the workspace couldn't verify, as a phone's signature that fails; one not there any more; a security key
    /// it couldn't register (`key_refused`); a challenge asked for another call, command or payload than the one sent
    /// with it, or another device's (`mismatch`); or one asked for a call the device makes without one (`not_needed`).
    ApprovalRefused { why: ApprovalRefusedWhy },
    /// A call sent with an approval the workspace can't read: the phone asks for a challenge, and signs it (ADR-119).
    ApprovalRequired,
    /// A challenge expired, used already, or unknown, as after the workspace restarted: the phone asks for another.
    ApprovalExpired,
    /// What the call acts on changed since its challenge was made: the phone shows it as it is now and asks again.
    ApprovalStale { revision: String },
    /// The device has no approver the owner let approve, or it was revoked: approvals need turning on again.
    ApprovalNotEnrolled,
    /// An approval key not enrolled, or an approver not changed: the enrollment expired, used or unknown (`enrollment`),
    /// another device's (`other_device`); a device not paired with the workspace any more (`device`); a key that isn't
    /// P-256 or a signature with it that fails (`proof`); a key another approver has (`key_taken`); an attestation that
    /// doesn't verify or shows a key weaker than the workspace takes (`attestation`), or one the workspace can't verify
    /// yet (`attestation_unavailable`); an approver not there (`not_found`) or revoked (`revoked`).
    ApproverRefused { why: ApproverRefusedWhy },
    /// A message refused while another tool has its conversation open: which, by the agent it is.
    OpenElsewhere { agent: OpenElsewhereAgent },
    /// A workspace that takes no workers, takes them only by its operator's certificates, or whose workers' projects its operator sets.
    WorkersOff { why: WorkersOffWhy },
    /// A worker not removed, updated, added or changed, or a file it couldn't give: why, in the words of what manages the
    /// workspace's workers, which its workspace says.
    WorkerRefused { why: WorkerRefusedWhy },
    /// A folder snapshot not made: an earlier one still downloading, the worker unavailable, staged files missing, the
    /// checkout moved meanwhile, or none verified; or, which its workspace says, the workspace's copy behind or the worker's refusal.
    FolderSnapshotRefused { why: FolderSnapshotRefusedWhy },
    /// A person's own agent connection not changed: one at work, not saved, not supported here, its parts not right, a
    /// shell command for its path, modes that don't hold, one being checked, not saved yet; or blocked, which its workspace says.
    AgentConnectionRefused { why: AgentConnectionRefusedWhy },
    /// A goal refused: not a task's conversation, too long or empty, a task no longer open, or sent with attachments.
    GoalRefused { why: GoalRefusedWhy },
    /// Althar Cloud refused a change to the person's account, or couldn't be asked: why, and the handle its words name
    /// where it was taken. `signed_out`: this computer isn't signed in any more; `confirm`: the person proves it is them
    /// with a passkey first; `sign_in_again`: with no passkey, a sign-in from the last ten minutes is that proof;
    /// `another_account`: asked of one account, while this computer has since signed in to another, so nothing was done.
    CloudRefused {
        why: CloudRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        handle: Option<String>,
    },
    /// The person's instructions not kept: longer than a set of them may be; `most` is the workspace's limit.
    InstructionsRefused {
        why: InstructionsRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        most: Option<i64>,
    },
    /// A preset not kept: no task or parts said to keep, or another preset has its name.
    PresetRefused {
        why: PresetRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A change a task can't start or make as asked (a task is a conversation plus parts): why, with the change, the
    /// repository, the repositories it has, a branch, a preset or the worker's limit its words name. One the merge line
    /// refused (`merge_line`) is said in its words, which its workspace says.
    ChangeRefused {
        why: ChangeRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repositories: Option<Vec<String>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        count: Option<i64>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        most: Option<i64>,
    },
    /// A choice about the review after a merge that can't be made now.
    MergeReviewRefused { why: MergeReviewRefusedWhy },
    /// A skill not installed: skills off in the workspace, or a source that isn't a GitHub repository.
    SkillRefused {
        why: SkillRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    /// An MCP server not added or removed: why, with the server's name, the agents that have one of it, or the variable's
    /// or header's name not one. Where an agent's file wasn't changed (`unchanged`), its workspace says why in its own words.
    ServerRefused {
        why: ServerRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        agents: Option<Vec<String>>,
    },
    /// A turn not undone: why, and the files it concerns, which its words list.
    UndoRefused {
        why: UndoRefusedWhy,
        files: Vec<String>,
    },
    /// A branch the person asked for that wasn't made: why, with the repository, the branch, where it would be (`where`,
    /// as the host names it) and what the host or git said (`said`), for one it didn't take.
    BranchRefused {
        why: BranchRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        r#where: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// A task's screenshots not posted: a picture no longer kept, by its caption, every one left out, none yet, or a host that takes none.
    ScreenshotsRefused {
        why: ScreenshotsRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        service: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        noun: Option<String>,
    },
    /// A pull request not attached to a task: why, with the pull request by its name (GitHub PR #12), its state, its
    /// branch, where it is (`path`), where the task pushes (`pushes`), the task in the way (`task`), the files it concerns
    /// by their paths, the repositories the task changes, and what its host said, for one it refused.
    AttachRefused {
        why: AttachRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        state: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        pushes: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        task: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        files: Option<Vec<String>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repositories: Option<Vec<String>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// A review of a pull request not started or run: why, with the pull request by its name, its state, where it is
    /// (`path`), the repositories on a connected host, and what its host or git said (`said`).
    ReviewRefused {
        why: ReviewRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        state: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repositories: Option<Vec<String>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// Running the project, a branch or a pull request as asked, or keeping how it runs, that can't be: why, with the
    /// repository named or those it has (in the project, or in the task: `task`), what was asked to run, the worker, the
    /// branch or pull request (`on`) and the port. What names the workspace's computer, and what a worker or a fetch said, its
    /// workspace says.
    LaunchRefused {
        why: LaunchRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repositories: Option<Vec<String>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        task: Option<bool>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        runnable: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        worker: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        on: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<i64>,
    },
    /// Where a task runs, that can't be as asked: why, as a worker's own check or the task's plan finds it, with the
    /// worker by name (`name`), how many repositories and the most it takes, its free disk, the lead's model, what its
    /// sandbox or agent said (`problem`), and where the workspace is (`workspace`). One whose work couldn't come back its workspace says.
    /// Moved to Local while it runs on a worker (`on_worker`): it moves to the workspace first. Its worker connected but its work
    /// not come back (`kept_there`): it stays there with it, whatever the person said of its last turn, and `problem` says why.
    /// A worker that can't fetch the project's repository from its code host (`fetch`): which (`repository`), from where
    /// (`host`), what git said there (`problem`), and the commands that sign its git in, where the host has them (`signIn`).
    PlacementRefused {
        why: PlacementRefusedWhy,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        count: Option<i64>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        most: Option<i64>,
        #[serde(rename = "freeMib")]
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(serialize_with = "some_number")]
        free_mib: Option<f64>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        problem: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        #[serde(rename = "signIn")]
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        sign_in: Option<Vec<String>>,
    },
    /// A code a newer workspace has that this release doesn't know: read, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ErrorCode {
    /// The code's name, its `_tag`, and `Unknown` for one this release doesn't know.
    pub fn tag(&self) -> &'static str {
        match self {
            Self::ApiVersionMismatch { .. } => "ApiVersionMismatch",
            Self::WorkspaceLacks { .. } => "WorkspaceLacks",
            Self::WorkspaceKeeps { .. } => "WorkspaceKeeps",
            Self::PersonRequired { .. } => "PersonRequired",
            Self::Forbidden { .. } => "Forbidden",
            Self::NotFound { .. } => "NotFound",
            Self::TaskRefused { .. } => "TaskRefused",
            Self::ShipRefused { .. } => "ShipRefused",
            Self::CantMerge { .. } => "CantMerge",
            Self::NotInWorkspace { .. } => "NotInWorkspace",
            Self::NoChangeToOpen { .. } => "NoChangeToOpen",
            Self::ChangedSinceSeen { .. } => "ChangedSinceSeen",
            Self::DraftChanged { .. } => "DraftChanged",
            Self::NoRoom { .. } => "NoRoom",
            Self::SessionRunning => "SessionRunning",
            Self::NoSession => "NoSession",
            Self::RetryRefused => "RetryRefused",
            Self::NothingToClear => "NothingToClear",
            Self::AlreadyDelivered => "AlreadyDelivered",
            Self::AttentionClosed => "AttentionClosed",
            Self::QuestionUnanswered => "QuestionUnanswered",
            Self::AlwaysNotOffered => "AlwaysNotOffered",
            Self::NothingToWaitFor => "NothingToWaitFor",
            Self::NotHeld => "NotHeld",
            Self::RulesChanged => "RulesChanged",
            Self::NotARepository { .. } => "NotARepository",
            Self::FolderRefused { .. } => "FolderRefused",
            Self::CloneRefused { .. } => "CloneRefused",
            Self::PublishRefused { .. } => "PublishRefused",
            Self::RepositoryRefused { .. } => "RepositoryRefused",
            Self::RepositoriesNeeded { .. } => "RepositoriesNeeded",
            Self::BranchNotFound { .. } => "BranchNotFound",
            Self::ProjectRefused { .. } => "ProjectRefused",
            Self::UnknownAgent { .. } => "UnknownAgent",
            Self::DocumentRefused { .. } => "DocumentRefused",
            Self::TableRefused { .. } => "TableRefused",
            Self::ImageRefused { .. } => "ImageRefused",
            Self::FileRefused { .. } => "FileRefused",
            Self::NoteRefused { .. } => "NoteRefused",
            Self::NotConnected { .. } => "NotConnected",
            Self::NotAnIssue { .. } => "NotAnIssue",
            Self::CliSignedOut => "CliSignedOut",
            Self::CliUnanswered { .. } => "CliUnanswered",
            Self::CliElsewhere { .. } => "CliElsewhere",
            Self::OtherAccount { .. } => "OtherAccount",
            Self::ConnectorFailed { .. } => "ConnectorFailed",
            Self::PushRefused { .. } => "PushRefused",
            Self::GitFailed => "GitFailed",
            Self::GitMissing { .. } => "GitMissing",
            Self::SignOutFailed { .. } => "SignOutFailed",
            Self::AccountRefused { .. } => "AccountRefused",
            Self::OutwardUncertain => "OutwardUncertain",
            Self::DraftClosed { .. } => "DraftClosed",
            Self::DraftUntitled => "DraftUntitled",
            Self::ChangesClosed { .. } => "ChangesClosed",
            Self::ReviewDraftClosed { .. } => "ReviewDraftClosed",
            Self::ReviewDraftIncomplete { .. } => "ReviewDraftIncomplete",
            Self::RuleOnAnotherList { .. } => "RuleOnAnotherList",
            Self::CommandIdReused => "CommandIdReused",
            Self::OptionUnavailable { .. } => "OptionUnavailable",
            Self::TurnInProgress => "TurnInProgress",
            Self::CoordinatorUnavailable { .. } => "CoordinatorUnavailable",
            Self::DatabaseInUse => "DatabaseInUse",
            Self::DiskFull => "DiskFull",
            Self::SnapshotRequired { .. } => "SnapshotRequired",
            Self::RequestFailed => "RequestFailed",
            Self::ConnectionClosed => "ConnectionClosed",
            Self::CommandRefused { .. } => "CommandRefused",
            Self::DeviceRefused { .. } => "DeviceRefused",
            Self::ConnectionRefused { .. } => "ConnectionRefused",
            Self::PhonesRefused { .. } => "PhonesRefused",
            Self::RelayRefused { .. } => "RelayRefused",
            Self::PairingRefused { .. } => "PairingRefused",
            Self::ApprovalRefused { .. } => "ApprovalRefused",
            Self::ApprovalRequired => "ApprovalRequired",
            Self::ApprovalExpired => "ApprovalExpired",
            Self::ApprovalStale { .. } => "ApprovalStale",
            Self::ApprovalNotEnrolled => "ApprovalNotEnrolled",
            Self::ApproverRefused { .. } => "ApproverRefused",
            Self::OpenElsewhere { .. } => "OpenElsewhere",
            Self::WorkersOff { .. } => "WorkersOff",
            Self::WorkerRefused { .. } => "WorkerRefused",
            Self::FolderSnapshotRefused { .. } => "FolderSnapshotRefused",
            Self::AgentConnectionRefused { .. } => "AgentConnectionRefused",
            Self::GoalRefused { .. } => "GoalRefused",
            Self::CloudRefused { .. } => "CloudRefused",
            Self::InstructionsRefused { .. } => "InstructionsRefused",
            Self::PresetRefused { .. } => "PresetRefused",
            Self::ChangeRefused { .. } => "ChangeRefused",
            Self::MergeReviewRefused { .. } => "MergeReviewRefused",
            Self::SkillRefused { .. } => "SkillRefused",
            Self::ServerRefused { .. } => "ServerRefused",
            Self::UndoRefused { .. } => "UndoRefused",
            Self::BranchRefused { .. } => "BranchRefused",
            Self::ScreenshotsRefused { .. } => "ScreenshotsRefused",
            Self::AttachRefused { .. } => "AttachRefused",
            Self::ReviewRefused { .. } => "ReviewRefused",
            Self::LaunchRefused { .. } => "LaunchRefused",
            Self::PlacementRefused { .. } => "PlacementRefused",
            Self::Unknown => "Unknown",
        }
    }
}

/// What `PersonRequired` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonRequiredWhy {
    Socket,
    Trackers,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl PersonRequiredWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Socket => "socket",
            Self::Trackers => "trackers",
            Self::Unknown => "unknown",
        }
    }
}

/// What `Forbidden` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForbiddenWhy {
    Admin,
    Goals,
    Network,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ForbiddenWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Goals => "goals",
            Self::Network => "network",
            Self::Unknown => "unknown",
        }
    }
}

/// What isn't there any more, by the word the interface names it with (docs/glossary.md): a `call` is a request for
/// the person's attention, a `message` an item of a thread, a `worktree` a task's. A push with no `remote` to go to and
/// a model no account the project uses offers (`offered_model`) are said their own way, as are what a workspace asked of
/// its workers and its windows on other computers lacks: a worker it hasn't, a project not on it (`project_here`), a
/// file a worker couldn't give (`worker_file`), a task's file by its path (`task_file`), a terminal by its id, a picture
/// it doesn't keep, a folder snapshot, and a worker's preview's connection (`preview`).
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gone {
    Project,
    Task,
    Worktree,
    Message,
    Plan,
    Automation,
    Call,
    Agent,
    Folder,
    Account,
    Repository,
    Output,
    Document,
    File,
    Note,
    Preset,
    Helper,
    Change,
    Remote,
    OfferedModel,
    Worker,
    ProjectHere,
    WorkerFile,
    TaskFile,
    Terminal,
    Picture,
    Snapshot,
    Preview,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl Gone {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Task => "task",
            Self::Worktree => "worktree",
            Self::Message => "message",
            Self::Plan => "plan",
            Self::Automation => "automation",
            Self::Call => "call",
            Self::Agent => "agent",
            Self::Folder => "folder",
            Self::Account => "account",
            Self::Repository => "repository",
            Self::Output => "output",
            Self::Document => "document",
            Self::File => "file",
            Self::Note => "note",
            Self::Preset => "preset",
            Self::Helper => "helper",
            Self::Change => "change",
            Self::Remote => "remote",
            Self::OfferedModel => "offered_model",
            Self::Worker => "worker",
            Self::ProjectHere => "project_here",
            Self::WorkerFile => "worker_file",
            Self::TaskFile => "task_file",
            Self::Terminal => "terminal",
            Self::Picture => "picture",
            Self::Snapshot => "snapshot",
            Self::Preview => "preview",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a task wasn't changed as asked, as the runtime's TaskRefused says it.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskRefusal {
    Merged,
    BranchGone,
    Abandoned,
    NoTitle,
    TitleTooLong,
    FolderInUse,
    FolderInWay,
    NoLead,
    PullOpen,
    NoBoard,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl TaskRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merged => "merged",
            Self::BranchGone => "branch_gone",
            Self::Abandoned => "abandoned",
            Self::NoTitle => "no_title",
            Self::TitleTooLong => "title_too_long",
            Self::FolderInUse => "folder_in_use",
            Self::FolderInWay => "folder_in_way",
            Self::NoLead => "no_lead",
            Self::PullOpen => "pull_open",
            Self::NoBoard => "no_board",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a task can't ship as asked (a task is a conversation plus parts, "A tweak waits for Ship").
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipRefusal {
    Held,
    Working,
    Nothing,
    NotShipping,
    Merging,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ShipRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Held => "held",
            Self::Working => "working",
            Self::Nothing => "nothing",
            Self::NotShipping => "not_shipping",
            Self::Merging => "merging",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a task's branch can't merge here: the runtime's CantMerge says each.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeRefusal {
    PullRequest,
    Settled,
    Changed,
    Conflicts,
    Resolving,
    Busy,
    Submodule,
    Unreadable,
    Untracked,
    Moved,
    Missing,
    Nothing,
    Astray,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl MergeRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PullRequest => "pull_request",
            Self::Settled => "settled",
            Self::Changed => "changed",
            Self::Conflicts => "conflicts",
            Self::Resolving => "resolving",
            Self::Busy => "busy",
            Self::Submodule => "submodule",
            Self::Unreadable => "unreadable",
            Self::Untracked => "untracked",
            Self::Moved => "moved",
            Self::Missing => "missing",
            Self::Nothing => "nothing",
            Self::Astray => "astray",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a task's work on its worker didn't reach its code host, as the runtime's NotInWorkspace says it: the worker isn't connected
/// (`kept`), its release can't push (`old`), it isn't signed in to the host for git (`sign_in`), or the host refused the push
/// (`push`). A workspace of the release before said `unsent`, its last work not copied workspace yet, which this one never does.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotInWorkspaceWhy {
    Unsent,
    Kept,
    Old,
    SignIn,
    Push,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl NotInWorkspaceWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unsent => "unsent",
            Self::Kept => "kept",
            Self::Old => "old",
            Self::SignIn => "sign_in",
            Self::Push => "push",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a task has no pull request to open: at work, settled, one open, nothing new, changes not committed, or conflicts.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenRefusal {
    Working,
    Settled,
    Opened,
    Nothing,
    Uncommitted,
    Conflicts,
    Elsewhere,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl OpenRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Settled => "settled",
            Self::Opened => "opened",
            Self::Nothing => "nothing",
            Self::Uncommitted => "uncommitted",
            Self::Conflicts => "conflicts",
            Self::Elsewhere => "elsewhere",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ChangedSinceSeen` says in its `what`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangedSinceSeenWhat {
    Branch,
    Folder,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ChangedSinceSeenWhat {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Folder => "folder",
            Self::Unknown => "unknown",
        }
    }
}

/// What `DraftChanged` says in its `what`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftChangedWhat {
    Review,
    Issue,
    Automation,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl DraftChangedWhat {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::Issue => "issue",
            Self::Automation => "automation",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a folder won't be a project's repository as it is, as the runtime's FolderRefused says each.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderRefusal {
    Unreadable,
    TooWide,
    TooMany,
    BrokenRepository,
    RepositoriesInside,
    Taken,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl FolderRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::TooWide => "too_wide",
            Self::TooMany => "too_many",
            Self::BrokenRepository => "broken_repository",
            Self::RepositoriesInside => "repositories_inside",
            Self::Taken => "taken",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a repository couldn't be cloned: single sign-on first, not there for the sign-in, its host not reached, or git failed otherwise.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloneRefusal {
    Sso,
    NotFound,
    Unreachable,
    Failed,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl CloneRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sso => "sso",
            Self::NotFound => "not_found",
            Self::Unreachable => "unreachable",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a project's repository couldn't be put on a host: it has a remote, the name is taken there, or pushing to it failed.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishRefusal {
    HasRemote,
    Taken,
    PushFailed,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl PublishRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HasRemote => "has_remote",
            Self::Taken => "taken",
            Self::PushFailed => "push_failed",
            Self::Unknown => "unknown",
        }
    }
}

/// What `RepositoryRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryRefusedWhy {
    Taken,
    NoName,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl RepositoryRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Taken => "taken",
            Self::NoName => "no_name",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a project can't be changed so.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectRefusal {
    NoName,
    LastRepository,
    NoRole,
    NotAFork,
    NoUpstreamAccess,
    IdTaken,
    BadSetup,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ProjectRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoName => "no_name",
            Self::LastRepository => "last_repository",
            Self::NoRole => "no_role",
            Self::NotAFork => "not_a_fork",
            Self::NoUpstreamAccess => "no_upstream_access",
            Self::IdTaken => "id_taken",
            Self::BadSetup => "bad_setup",
            Self::Unknown => "unknown",
        }
    }
}

/// What `DocumentRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentRefusedWhy {
    NotMarkdown,
    Outside,
    TooLarge,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl DocumentRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotMarkdown => "not_markdown",
            Self::Outside => "outside",
            Self::TooLarge => "too_large",
            Self::Unknown => "unknown",
        }
    }
}

/// What `TableRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableRefusedWhy {
    NotTable,
    Outside,
    TooLarge,
    Broken,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl TableRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotTable => "not_table",
            Self::Outside => "outside",
            Self::TooLarge => "too_large",
            Self::Broken => "broken",
            Self::Unknown => "unknown",
        }
    }
}

/// Why an image sent with a message isn't sent.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageRefusal {
    Unsupported,
    TooLarge,
    TooMany,
    Missing,
    Unkept,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ImageRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::TooLarge => "too_large",
            Self::TooMany => "too_many",
            Self::Missing => "missing",
            Self::Unkept => "unkept",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a file or folder sent with a message isn't sent.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRefusal {
    TooLarge,
    TooManyFiles,
    TooMany,
    TooMuch,
    Unreadable,
    Missing,
    Nowhere,
    Gone,
    InWay,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl FileRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::TooManyFiles => "too_many_files",
            Self::TooMany => "too_many",
            Self::TooMuch => "too_much",
            Self::Unreadable => "unreadable",
            Self::Missing => "missing",
            Self::Nowhere => "nowhere",
            Self::Gone => "gone",
            Self::InWay => "in_way",
            Self::Unknown => "unknown",
        }
    }
}

/// What `NoteRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteRefusedWhy {
    Empty,
    Long,
    Full,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl NoteRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Long => "long",
            Self::Full => "full",
            Self::Unknown => "unknown",
        }
    }
}

/// What a code host or tracker said no to, or why it couldn't be asked, as the connectors' ConnectorFailed says it.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostRefusal {
    Unauthorized,
    Forbidden,
    NotFound,
    RateLimited,
    Unreachable,
    Rejected,
    InvalidResponse,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl HostRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::RateLimited => "rate_limited",
            Self::Unreachable => "unreachable",
            Self::Rejected => "rejected",
            Self::InvalidResponse => "invalid_response",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a push didn't go, as the runtime's PushRefused says it. One a connection's sign-in pushed and its host refused
/// (`sign_in_denied`, `sign_in_forbidden`) names the account and what its host's tokens need, which its workspace says.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushRefusal {
    Behind,
    Denied,
    Forbidden,
    Protected,
    Unreachable,
    Unanswered,
    Refused,
    Failed,
    Moved,
    Never,
    ContributorForcePush,
    MaintainerEditsDisabled,
    ForkGone,
    Unplaced,
    NoPushAddress,
    SignInDenied,
    SignInForbidden,
    Queued,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl PushRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Behind => "behind",
            Self::Denied => "denied",
            Self::Forbidden => "forbidden",
            Self::Protected => "protected",
            Self::Unreachable => "unreachable",
            Self::Unanswered => "unanswered",
            Self::Refused => "refused",
            Self::Failed => "failed",
            Self::Moved => "moved",
            Self::Never => "never",
            Self::ContributorForcePush => "contributor_force_push",
            Self::MaintainerEditsDisabled => "maintainer_edits_disabled",
            Self::ForkGone => "fork_gone",
            Self::Unplaced => "unplaced",
            Self::NoPushAddress => "no_push_address",
            Self::SignInDenied => "sign_in_denied",
            Self::SignInForbidden => "sign_in_forbidden",
            Self::Queued => "queued",
            Self::Unknown => "unknown",
        }
    }
}

/// A project's Repository files switches, as a push of protected files needs them.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RepositorySwitch {
    WriteSkills,
    WriteOpenSpec,
    PushProtected,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl RepositorySwitch {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WriteSkills => "writeSkills",
            Self::WriteOpenSpec => "writeOpenSpec",
            Self::PushProtected => "pushProtected",
            Self::Unknown => "unknown",
        }
    }
}

/// The system a workspace's computer runs, by which it gets git.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitSystem {
    Macos,
    Windows,
    Linux,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl GitSystem {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Unknown => "unknown",
        }
    }
}

/// Why an account can't be added, renamed or removed.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountRefusal {
    NoRoom,
    NotAFolder,
    Usual,
    Taken,
    NoName,
    One,
    NoTerminal,
    Host,
    NoSignOut,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl AccountRefusal {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoRoom => "no_room",
            Self::NotAFolder => "not_a_folder",
            Self::Usual => "usual",
            Self::Taken => "taken",
            Self::NoName => "no_name",
            Self::One => "one",
            Self::NoTerminal => "no_terminal",
            Self::Host => "host",
            Self::NoSignOut => "no_sign_out",
            Self::Unknown => "unknown",
        }
    }
}

/// What `DraftClosed` says in its `state`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftClosedState {
    Filed,
    Discarded,
    Filing,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl DraftClosedState {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Filed => "filed",
            Self::Discarded => "discarded",
            Self::Filing => "filing",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ChangesClosed` says in its `state`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangesClosedState {
    Applied,
    Discarded,
    Applying,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ChangesClosedState {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Discarded => "discarded",
            Self::Applying => "applying",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ReviewDraftClosed` says in its `state`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDraftClosedState {
    Posted,
    Discarded,
    Posting,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ReviewDraftClosedState {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Posted => "posted",
            Self::Discarded => "discarded",
            Self::Posting => "posting",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ReviewDraftIncomplete` says in its `missing`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDraftIncompleteMissing {
    Verdict,
    Summary,
    Comment,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ReviewDraftIncompleteMissing {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verdict => "verdict",
            Self::Summary => "summary",
            Self::Comment => "comment",
            Self::Unknown => "unknown",
        }
    }
}

/// What `RuleOnAnotherList` says in its `list`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleOnAnotherListList {
    Ask,
    Never,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl RuleOnAnotherListList {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Never => "never",
            Self::Unknown => "unknown",
        }
    }
}

/// What `SnapshotRequired` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotRequiredWhy {
    Unconfirmed,
    Moved,
    Elsewhere,
    Mismatch,
    TooOld,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl SnapshotRequiredWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unconfirmed => "unconfirmed",
            Self::Moved => "moved",
            Self::Elsewhere => "elsewhere",
            Self::Mismatch => "mismatch",
            Self::TooOld => "too_old",
            Self::Unknown => "unknown",
        }
    }
}

/// What `CommandRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandRefusedWhy {
    OutcomeUnknown,
    Unrecorded,
    BadId,
    Unencodable,
    IdReused,
    TooMany,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl CommandRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OutcomeUnknown => "outcome_unknown",
            Self::Unrecorded => "unrecorded",
            Self::BadId => "bad_id",
            Self::Unencodable => "unencodable",
            Self::IdReused => "id_reused",
            Self::TooMany => "too_many",
            Self::Unknown => "unknown",
        }
    }
}

/// What `DeviceRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceRefusedWhy {
    Unauthenticated,
    ConnectionUnauthenticated,
    Revoked,
    KeyTaken,
    TooMany,
    NotFound,
    NotAConnection,
    Unreadable,
    BadRequest,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl DeviceRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unauthenticated => "unauthenticated",
            Self::ConnectionUnauthenticated => "connection_unauthenticated",
            Self::Revoked => "revoked",
            Self::KeyTaken => "key_taken",
            Self::TooMany => "too_many",
            Self::NotFound => "not_found",
            Self::NotAConnection => "not_a_connection",
            Self::Unreadable => "unreadable",
            Self::BadRequest => "bad_request",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ConnectionRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionRefusedWhy {
    Refused,
    NoSocket,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ConnectionRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::NoSocket => "no_socket",
            Self::Unknown => "unknown",
        }
    }
}

/// What `PhonesRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhonesRefusedWhy {
    Unsaved,
    Certificate,
    PortTaken,
    ShutUnsaved,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl PhonesRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unsaved => "unsaved",
            Self::Certificate => "certificate",
            Self::PortTaken => "port_taken",
            Self::ShutUnsaved => "shut_unsaved",
            Self::Unknown => "unknown",
        }
    }
}

/// What `RelayRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayRefusedWhy {
    Unsaved,
    Key,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl RelayRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unsaved => "unsaved",
            Self::Key => "key",
            Self::Unknown => "unknown",
        }
    }
}

/// What `PairingRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingRefusedWhy {
    Code,
    TooMany,
    Unreachable,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl PairingRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::TooMany => "too_many",
            Self::Unreachable => "unreachable",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ApprovalRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRefusedWhy {
    Unverified,
    Unavailable,
    KeyRefused,
    Mismatch,
    NotNeeded,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ApprovalRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::Unavailable => "unavailable",
            Self::KeyRefused => "key_refused",
            Self::Mismatch => "mismatch",
            Self::NotNeeded => "not_needed",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ApproverRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApproverRefusedWhy {
    Enrollment,
    OtherDevice,
    Device,
    Proof,
    KeyTaken,
    Attestation,
    AttestationUnavailable,
    NotFound,
    Revoked,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ApproverRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enrollment => "enrollment",
            Self::OtherDevice => "other_device",
            Self::Device => "device",
            Self::Proof => "proof",
            Self::KeyTaken => "key_taken",
            Self::Attestation => "attestation",
            Self::AttestationUnavailable => "attestation_unavailable",
            Self::NotFound => "not_found",
            Self::Revoked => "revoked",
            Self::Unknown => "unknown",
        }
    }
}

/// What `OpenElsewhere` says in its `agent`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenElsewhereAgent {
    ClaudeCode,
    Codex,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl OpenElsewhereAgent {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
            Self::Unknown => "unknown",
        }
    }
}

/// What `WorkersOff` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkersOffWhy {
    None,
    Certificates,
    Operator,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl WorkersOffWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Certificates => "certificates",
            Self::Operator => "operator",
            Self::Unknown => "unknown",
        }
    }
}

/// What `WorkerRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerRefusedWhy {
    NotRemoved,
    NotUpdated,
    NotAdded,
    NotChanged,
    FileUnread,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl WorkerRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRemoved => "not_removed",
            Self::NotUpdated => "not_updated",
            Self::NotAdded => "not_added",
            Self::NotChanged => "not_changed",
            Self::FileUnread => "file_unread",
            Self::Unknown => "unknown",
        }
    }
}

/// What `FolderSnapshotRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderSnapshotRefusedWhy {
    Downloading,
    Unavailable,
    Unstaged,
    Moved,
    Unverified,
    Behind,
    WorkerSaid,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl FolderSnapshotRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Downloading => "downloading",
            Self::Unavailable => "unavailable",
            Self::Unstaged => "unstaged",
            Self::Moved => "moved",
            Self::Unverified => "unverified",
            Self::Behind => "behind",
            Self::WorkerSaid => "worker_said",
            Self::Unknown => "unknown",
        }
    }
}

/// What `AgentConnectionRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentConnectionRefusedWhy {
    Active,
    Unsaved,
    Unsupported,
    Invalid,
    Shell,
    Modes,
    Checking,
    NotSaved,
    Blocked,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl AgentConnectionRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Unsaved => "unsaved",
            Self::Unsupported => "unsupported",
            Self::Invalid => "invalid",
            Self::Shell => "shell",
            Self::Modes => "modes",
            Self::Checking => "checking",
            Self::NotSaved => "not_saved",
            Self::Blocked => "blocked",
            Self::Unknown => "unknown",
        }
    }
}

/// What `GoalRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalRefusedWhy {
    NotTask,
    Length,
    Closed,
    Attachments,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl GoalRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotTask => "not_task",
            Self::Length => "length",
            Self::Closed => "closed",
            Self::Attachments => "attachments",
            Self::Unknown => "unknown",
        }
    }
}

/// What `CloudRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudRefusedWhy {
    Unreachable,
    SignedOut,
    NameMalformed,
    HandleMalformed,
    HandleTaken,
    PictureUnreadable,
    PictureTooLarge,
    Confirm,
    SignInAgain,
    SoleOwner,
    Gone,
    AnotherAccount,
    Refused,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl CloudRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::SignedOut => "signed_out",
            Self::NameMalformed => "name_malformed",
            Self::HandleMalformed => "handle_malformed",
            Self::HandleTaken => "handle_taken",
            Self::PictureUnreadable => "picture_unreadable",
            Self::PictureTooLarge => "picture_too_large",
            Self::Confirm => "confirm",
            Self::SignInAgain => "sign_in_again",
            Self::SoleOwner => "sole_owner",
            Self::Gone => "gone",
            Self::AnotherAccount => "another_account",
            Self::Refused => "refused",
            Self::Unknown => "unknown",
        }
    }
}

/// What `InstructionsRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstructionsRefusedWhy {
    Long,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl InstructionsRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Long => "long",
            Self::Unknown => "unknown",
        }
    }
}

/// What `PresetRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetRefusedWhy {
    NothingKept,
    NameTaken,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl PresetRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NothingKept => "nothing_kept",
            Self::NameTaken => "name_taken",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ChangeRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeRefusedWhy {
    QueueHeld,
    TaskGone,
    MergeLine,
    Unnamed,
    NoWorktree,
    NoRepository,
    NameTaken,
    NothingBelow,
    NothingWaited,
    StacksAndWaits,
    BranchTaken,
    WorkerRepositories,
    ReviewStays,
    ReviewFromPullRequest,
    NoReviewerModel,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ChangeRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::QueueHeld => "queue_held",
            Self::TaskGone => "task_gone",
            Self::MergeLine => "merge_line",
            Self::Unnamed => "unnamed",
            Self::NoWorktree => "no_worktree",
            Self::NoRepository => "no_repository",
            Self::NameTaken => "name_taken",
            Self::NothingBelow => "nothing_below",
            Self::NothingWaited => "nothing_waited",
            Self::StacksAndWaits => "stacks_and_waits",
            Self::BranchTaken => "branch_taken",
            Self::WorkerRepositories => "worker_repositories",
            Self::ReviewStays => "review_stays",
            Self::ReviewFromPullRequest => "review_from_pull_request",
            Self::NoReviewerModel => "no_reviewer_model",
            Self::Unknown => "unknown",
        }
    }
}

/// What `MergeReviewRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeReviewRefusedWhy {
    NoneWaiting,
    NoLead,
    TaskGone,
    NoReviewer,
    SavedWaiting,
    Merged,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl MergeReviewRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoneWaiting => "none_waiting",
            Self::NoLead => "no_lead",
            Self::TaskGone => "task_gone",
            Self::NoReviewer => "no_reviewer",
            Self::SavedWaiting => "saved_waiting",
            Self::Merged => "merged",
            Self::Unknown => "unknown",
        }
    }
}

/// What `SkillRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillRefusedWhy {
    Off,
    NotGithub,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl SkillRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::NotGithub => "not_github",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ServerRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerRefusedWhy {
    NotRead,
    NotInRepository,
    NotHad,
    Unchanged,
    NoAgent,
    BadName,
    Althar,
    Nowhere,
    Both,
    Scheme,
    Arguments,
    Variables,
    Headers,
    BadVariable,
    BadHeader,
    Taken,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ServerRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRead => "not_read",
            Self::NotInRepository => "not_in_repository",
            Self::NotHad => "not_had",
            Self::Unchanged => "unchanged",
            Self::NoAgent => "no_agent",
            Self::BadName => "bad_name",
            Self::Althar => "althar",
            Self::Nowhere => "nowhere",
            Self::Both => "both",
            Self::Scheme => "scheme",
            Self::Arguments => "arguments",
            Self::Variables => "variables",
            Self::Headers => "headers",
            Self::BadVariable => "bad_variable",
            Self::BadHeader => "bad_header",
            Self::Taken => "taken",
            Self::Unknown => "unknown",
        }
    }
}

/// What `UndoRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndoRefusedWhy {
    StopFirst,
    NotUndoable,
    Busy,
    SharedFolder,
    Unread,
    NoCheckpoint,
    IncompleteCheckpoint,
    FoldersMoved,
    EditedBetween,
    Changed,
    Outside,
    FolderChanged,
    FileChanged,
    Unchecked,
    BranchChanged,
    Edited,
    Staged,
    Link,
    Unrestored,
    InterruptedBranch,
    InterruptedFiles,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl UndoRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StopFirst => "stop_first",
            Self::NotUndoable => "not_undoable",
            Self::Busy => "busy",
            Self::SharedFolder => "shared_folder",
            Self::Unread => "unread",
            Self::NoCheckpoint => "no_checkpoint",
            Self::IncompleteCheckpoint => "incomplete_checkpoint",
            Self::FoldersMoved => "folders_moved",
            Self::EditedBetween => "edited_between",
            Self::Changed => "changed",
            Self::Outside => "outside",
            Self::FolderChanged => "folder_changed",
            Self::FileChanged => "file_changed",
            Self::Unchecked => "unchecked",
            Self::BranchChanged => "branch_changed",
            Self::Edited => "edited",
            Self::Staged => "staged",
            Self::Link => "link",
            Self::Unrestored => "unrestored",
            Self::InterruptedBranch => "interrupted_branch",
            Self::InterruptedFiles => "interrupted_files",
            Self::Unknown => "unknown",
        }
    }
}

/// What `BranchRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchRefusedWhy {
    NoClone,
    BadName,
    NotConnected,
    Unreachable,
    BranchesUnread,
    Unread,
    NotTaken,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl BranchRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoClone => "no_clone",
            Self::BadName => "bad_name",
            Self::NotConnected => "not_connected",
            Self::Unreachable => "unreachable",
            Self::BranchesUnread => "branches_unread",
            Self::Unread => "unread",
            Self::NotTaken => "not_taken",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ScreenshotsRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotsRefusedWhy {
    Unkept,
    AllLeftOut,
    None,
    NoPictures,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ScreenshotsRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unkept => "unkept",
            Self::AllLeftOut => "all_left_out",
            Self::None => "none",
            Self::NoPictures => "no_pictures",
            Self::Unknown => "unknown",
        }
    }
}

/// What `AttachRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachRefusedWhy {
    TaskClosed,
    LinkUnconnected,
    NotAPullRequest,
    OtherRepository,
    NoNumber,
    RepositoryUnconnected,
    Several,
    NotThere,
    HostSaid,
    Closed,
    Unplaced,
    ForkGone,
    EditsDisabled,
    CantPush,
    Elsewhere,
    Followed,
    SentTo,
    Unfetched,
    BranchTaken,
    LeadWorking,
    Uncommitted,
    Conflicts,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl AttachRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TaskClosed => "task_closed",
            Self::LinkUnconnected => "link_unconnected",
            Self::NotAPullRequest => "not_a_pull_request",
            Self::OtherRepository => "other_repository",
            Self::NoNumber => "no_number",
            Self::RepositoryUnconnected => "repository_unconnected",
            Self::Several => "several",
            Self::NotThere => "not_there",
            Self::HostSaid => "host_said",
            Self::Closed => "closed",
            Self::Unplaced => "unplaced",
            Self::ForkGone => "fork_gone",
            Self::EditsDisabled => "edits_disabled",
            Self::CantPush => "cant_push",
            Self::Elsewhere => "elsewhere",
            Self::Followed => "followed",
            Self::SentTo => "sent_to",
            Self::Unfetched => "unfetched",
            Self::BranchTaken => "branch_taken",
            Self::LeadWorking => "lead_working",
            Self::Uncommitted => "uncommitted",
            Self::Conflicts => "conflicts",
            Self::Unknown => "unknown",
        }
    }
}

/// What `ReviewRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewRefusedWhy {
    LinkUnconnected,
    NotAPullRequest,
    OtherRepository,
    NoNumber,
    RepositoryUnconnected,
    Several,
    NotThere,
    HostSaid,
    Unsupported,
    Closed,
    Unfetched,
    HeadMoved,
    NoAgent,
    Settled,
    NothingToRun,
    CopyElsewhere,
    NothingRuns,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ReviewRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LinkUnconnected => "link_unconnected",
            Self::NotAPullRequest => "not_a_pull_request",
            Self::OtherRepository => "other_repository",
            Self::NoNumber => "no_number",
            Self::RepositoryUnconnected => "repository_unconnected",
            Self::Several => "several",
            Self::NotThere => "not_there",
            Self::HostSaid => "host_said",
            Self::Unsupported => "unsupported",
            Self::Closed => "closed",
            Self::Unfetched => "unfetched",
            Self::HeadMoved => "head_moved",
            Self::NoAgent => "no_agent",
            Self::Settled => "settled",
            Self::NothingToRun => "nothing_to_run",
            Self::CopyElsewhere => "copy_elsewhere",
            Self::NothingRuns => "nothing_runs",
            Self::Unknown => "unknown",
        }
    }
}

/// What `LaunchRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchRefusedWhy {
    NoRepositoryNamed,
    BranchInWorktree,
    Aside,
    ProjectNotHere,
    TaskNotHere,
    RunnableGone,
    RepositoryNotHere,
    TaskRepositoryNotHere,
    NoWayToRun,
    WorkerOld,
    WorkerRefused,
    WorkerTaken,
    WorkerSaid,
    ProjectRemoved,
    OtherRepository,
    Unfetched,
    NoneToKeep,
    WhichRepository,
    NoneToRunIn,
    WhichRepositoryIn,
    PreviewStopped,
    PreviewUnreached,
    WorkerNoTask,
    NoWorktreeForWorker,
    WorkerNoTerminals,
    ProjectOffComputer,
    TaskOffComputer,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl LaunchRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoRepositoryNamed => "no_repository_named",
            Self::BranchInWorktree => "branch_in_worktree",
            Self::Aside => "aside",
            Self::ProjectNotHere => "project_not_here",
            Self::TaskNotHere => "task_not_here",
            Self::RunnableGone => "runnable_gone",
            Self::RepositoryNotHere => "repository_not_here",
            Self::TaskRepositoryNotHere => "task_repository_not_here",
            Self::NoWayToRun => "no_way_to_run",
            Self::WorkerOld => "worker_old",
            Self::WorkerRefused => "worker_refused",
            Self::WorkerTaken => "worker_taken",
            Self::WorkerSaid => "worker_said",
            Self::ProjectRemoved => "project_removed",
            Self::OtherRepository => "other_repository",
            Self::Unfetched => "unfetched",
            Self::NoneToKeep => "none_to_keep",
            Self::WhichRepository => "which_repository",
            Self::NoneToRunIn => "none_to_run_in",
            Self::WhichRepositoryIn => "which_repository_in",
            Self::PreviewStopped => "preview_stopped",
            Self::PreviewUnreached => "preview_unreached",
            Self::WorkerNoTask => "worker_no_task",
            Self::NoWorktreeForWorker => "no_worktree_for_worker",
            Self::WorkerNoTerminals => "worker_no_terminals",
            Self::ProjectOffComputer => "project_off_computer",
            Self::TaskOffComputer => "task_off_computer",
            Self::Unknown => "unknown",
        }
    }
}

/// What `PlacementRefused` says in its `why`.
///
/// A newer workspace may say others: one this release doesn't know reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementRefusedWhy {
    Aside,
    NoneFree,
    Started,
    NotUnderWay,
    NotBroughtBack,
    CloseFailed,
    UpdateWorkspace,
    Workspace,
    Review,
    Local,
    Lead,
    Repositories,
    Gone,
    Busy,
    Full,
    Agent,
    SignedOut,
    Unchecked,
    AgentStarts,
    Sandbox,
    Disk,
    Git,
    Model,
    OnWorker,
    KeptThere,
    Fetch,
    /// One a newer workspace says that this release doesn't know: read as `unknown`, and never sent.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl PlacementRefusedWhy {
    /// The word as the wire has it, and `unknown` for one this release doesn't know.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Aside => "aside",
            Self::NoneFree => "none_free",
            Self::Started => "started",
            Self::NotUnderWay => "not_under_way",
            Self::NotBroughtBack => "not_brought_back",
            Self::CloseFailed => "close_failed",
            Self::UpdateWorkspace => "update_workspace",
            Self::Workspace => "workspace",
            Self::Review => "review",
            Self::Local => "local",
            Self::Lead => "lead",
            Self::Repositories => "repositories",
            Self::Gone => "gone",
            Self::Busy => "busy",
            Self::Full => "full",
            Self::Agent => "agent",
            Self::SignedOut => "signed_out",
            Self::Unchecked => "unchecked",
            Self::AgentStarts => "agent_starts",
            Self::Sandbox => "sandbox",
            Self::Disk => "disk",
            Self::Git => "git",
            Self::Model => "model",
            Self::OnWorker => "on_worker",
            Self::KeptThere => "kept_there",
            Self::Fetch => "fetch",
            Self::Unknown => "unknown",
        }
    }
}

/// What isn't there any more, by the runtime's kind for it: the word the interface names it with. A kind not here has none.
pub const GONE: &[(&str, Gone)] = &[
    ("project", Gone::Project),
    ("task", Gone::Task),
    ("task thread", Gone::Task),
    ("thread", Gone::Task),
    ("task thread with a ready worktree", Gone::Worktree),
    ("thread item", Gone::Message),
    ("plan", Gone::Plan),
    ("automation", Gone::Automation),
    ("attention_request", Gone::Call),
    ("provider_session", Gone::Agent),
    ("folder", Gone::Folder),
    ("account", Gone::Account),
    ("repository", Gone::Repository),
    ("output", Gone::Output),
    ("document", Gone::Document),
    ("file", Gone::File),
    ("note", Gone::Note),
    ("preset", Gone::Preset),
    ("helper", Gone::Helper),
    ("change", Gone::Change),
    ("remote", Gone::Remote),
    ("offered_model", Gone::OfferedModel),
];

/// The codes whose words need no fact: the error's tag is its code.
pub const BARE: &[&str] = &[
    "SessionRunning",
    "NoSession",
    "RetryRefused",
    "NothingToClear",
    "AlreadyDelivered",
    "AttentionClosed",
    "QuestionUnanswered",
    "AlwaysNotOffered",
    "NothingToWaitFor",
    "NotHeld",
    "RulesChanged",
    "OutwardUncertain",
    "DraftUntitled",
    "CommandIdReused",
    "TurnInProgress",
    "DatabaseInUse",
];

/// The runtime's errors that carry their code whole, made as they are refused, and are said by it.
pub const CARRIED: &[&str] = &[
    "ChangeRefused",
    "MergeReviewRefused",
    "ServerRefused",
    "UndoRefused",
    "BranchRefused",
    "ScreenshotsRefused",
    "AttachRefused",
    "ReviewRefused",
    "LaunchRefused",
];
