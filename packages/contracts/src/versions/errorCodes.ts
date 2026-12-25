import { Effect, Option, Schema } from 'effect'

import { OpenLiterals, OpenUnion } from './open'

/*
 * What went wrong, as a code (docs/plans/refactor.md, 3.6). An ApiError says it twice: by `reason`, the runtime's
 * tag for it, and `message`, its words, which a client already released reads and shows as they are; and by `code`, a
 * stable name with the facts its words need, which a client of this release says in its own words (words/errorWords.ts),
 * so what it shows is its own release's, whatever release its workspace is. Each code is a struct told apart by `_tag`.
 * The set is open: a code a newer workspace adds reads as `Unknown`, and a fact of a known code that a client doesn't
 * know (a why) as `unknown`; a client says either by the workspace's message. A code that doesn't read at all, as one
 * whose facts are of another shape, reads as `Unknown` too: it costs a client the code's words, never the error.
 */

/** Why a task wasn't changed as asked, as the runtime's TaskRefused says it. */
const TaskRefusal = OpenLiterals(
  [
    'merged',
    'branch_gone',
    'abandoned',
    'no_title',
    'title_too_long',
    'folder_in_use',
    'folder_in_way',
    'no_lead',
    'pull_open',
    'no_board',
  ],
  'unknown',
)

/** Why a task can't ship as asked (a task is a conversation plus parts, "A tweak waits for Ship"). */
const ShipRefusal = OpenLiterals(['held', 'working', 'nothing', 'not_shipping', 'merging'], 'unknown')

/** Why a task's branch can't merge here: the runtime's CantMerge says each. */
const MergeRefusal = OpenLiterals(
  [
    'pull_request',
    'settled',
    'changed',
    'conflicts',
    'resolving',
    'busy',
    'submodule',
    'unreadable',
    'untracked',
    'moved',
    'missing',
    'nothing',
  ],
  'unknown',
)

/**
 * Why a task's work on its worker didn't reach its code host, as the runtime's NotInWorkspace says it: the worker isn't connected
 * (`kept`), its release can't push (`old`), it isn't signed in to the host for git (`sign_in`), or the host refused the push
 * (`push`). A workspace of the release before said `unsent`, its last work not copied workspace yet, which this one never does.
 */
const NotInWorkspaceWhy = OpenLiterals(['unsent', 'kept', 'old', 'sign_in', 'push'], 'unknown')

/** Why a task has no pull request to open: at work, settled, one open, nothing new, changes not committed, or conflicts. */
const OpenRefusal = OpenLiterals(['working', 'settled', 'opened', 'nothing', 'uncommitted', 'conflicts'], 'unknown')

/**
 * What isn't there any more, by the word the interface names it with (docs/glossary.md): a `call` is a request for
 * the person's attention, a `message` an item of a thread, a `worktree` a task's. A push with no `remote` to go to and
 * a model no account the project uses offers (`offered_model`) are said their own way, as are what a workspace asked of
 * its workers and its windows on other computers lacks: a worker it hasn't, a project not on it (`project_here`), a
 * file a worker couldn't give (`worker_file`), a task's file by its path (`task_file`), a terminal by its id, a picture
 * it doesn't keep, a folder snapshot, and a worker's preview's connection (`preview`).
 */
const Gone = OpenLiterals(
  [
    'project',
    'task',
    'worktree',
    'message',
    'plan',
    'automation',
    'call',
    'agent',
    'folder',
    'account',
    'repository',
    'output',
    'document',
    'file',
    'note',
    'preset',
    'helper',
    'change',
    'remote',
    'offered_model',
    'worker',
    'project_here',
    'worker_file',
    'task_file',
    'terminal',
    'picture',
    'snapshot',
    'preview',
  ],
  'unknown',
)

/** Why a folder won't be a project's repository as it is, as the runtime's FolderRefused says each. */
const FolderRefusal = OpenLiterals(['unreadable', 'too_wide', 'too_many', 'broken_repository', 'repositories_inside', 'taken'], 'unknown')

/** Why a repository couldn't be cloned: single sign-on first, not there for the sign-in, its host not reached, or git failed otherwise. */
const CloneRefusal = OpenLiterals(['sso', 'not_found', 'unreachable', 'failed'], 'unknown')

/** The system a workspace's computer runs, by which it gets git. */
const GitSystem = OpenLiterals(['macos', 'windows', 'linux'], 'unknown')

/** Why a project's repository couldn't be put on a host: it has a remote, the name is taken there, or pushing to it failed. */
const PublishRefusal = OpenLiterals(['has_remote', 'taken', 'push_failed'], 'unknown')

/** Why a project can't be changed so. */
const ProjectRefusal = OpenLiterals(
  ['no_name', 'last_repository', 'no_role', 'not_a_fork', 'no_upstream_access', 'id_taken', 'bad_setup'],
  'unknown',
)

/** Why an image sent with a message isn't sent. */
const ImageRefusal = OpenLiterals(['unsupported', 'too_large', 'too_many', 'missing', 'unkept'], 'unknown')

/** Why a file or folder sent with a message isn't sent. */
const FileRefusal = OpenLiterals(
  ['too_large', 'too_many_files', 'too_many', 'too_much', 'unreadable', 'missing', 'nowhere', 'gone', 'in_way'],
  'unknown',
)

/** Why an account can't be added, renamed or removed. */
const AccountRefusal = OpenLiterals(
  ['no_room', 'not_a_folder', 'usual', 'taken', 'no_name', 'one', 'no_terminal', 'host', 'no_sign_out'],
  'unknown',
)

/** What a code host or tracker said no to, or why it couldn't be asked, as the connectors' ConnectorFailed says it. */
const HostRefusal = OpenLiterals(
  ['unauthorized', 'forbidden', 'not_found', 'rate_limited', 'unreachable', 'rejected', 'invalid_response'],
  'unknown',
)

/**
 * Why a push didn't go, as the runtime's PushRefused says it. One a connection's sign-in pushed and its host refused
 * (`sign_in_denied`, `sign_in_forbidden`) names the account and what its host's tokens need, which its workspace says.
 */
const PushRefusal = OpenLiterals(
  [
    'behind',
    'denied',
    'forbidden',
    'protected',
    'unreachable',
    'unanswered',
    'refused',
    'failed',
    'moved',
    'never',
    'contributor_force_push',
    'maintainer_edits_disabled',
    'fork_gone',
    'unplaced',
    'no_push_address',
    'sign_in_denied',
    'sign_in_forbidden',
    'queued',
  ],
  'unknown',
)

/** A project's Repository files switches, as a push of protected files needs them. */
const RepositorySwitch = OpenLiterals(['writeSkills', 'writeOpenSpec', 'pushProtected'], 'unknown')

/** A code whose words need no fact: its name says it all. */
const bare = <const T extends string>(tag: T) => Schema.Struct({ _tag: Schema.Literal(tag) })

export const ErrorCode = OpenUnion(
  '_tag',
  [
    /**
     * A client and a workspace of different major versions: the one the workspace serves (`runtimeVersion`), and the one the
     * client said it speaks, left out where it said none. The same where the client refuses its workspace as it connects.
     * Read by clients of every major version, as they refuse each other, so its fields stay as they are, whatever
     * `API_VERSION` says: changed, a client of another major would say it by the workspace's message, not its own words.
     */
    Schema.Struct({
      _tag: Schema.Literal('ApiVersionMismatch'),
      runtimeVersion: Schema.Int,
      clientVersion: Schema.optional(Schema.Int),
    }),
    /** A call the client's workspace doesn't have, being of an older release: refused by the client before it went. */
    Schema.Struct({ _tag: Schema.Literal('WorkspaceLacks'), call: Schema.String }),
    /**
     * A call a window on another computer doesn't make on its workspace: refused by the window before it went, or, where
     * the window is the person's paired one, by the workspace, for a call that is its computer's own (`here`).
     */
    Schema.Struct({ _tag: Schema.Literal('WorkspaceKeeps'), call: Schema.String }),
    /**
     * A call that needs the person's own window: one a socket may not make (`socket`), or a tracker a socket set up,
     * whose links to projects stay with the person (`trackers`).
     */
    Schema.Struct({ _tag: Schema.Literal('PersonRequired'), why: OpenLiterals(['socket', 'trackers'], 'unknown') }),
    /**
     * A call only some of the person's clients make: pairing and removing devices, only their own clients (`admin`);
     * setting a goal (`goals`), which a workspace before 1 Dec 2026 took only from a client that gives the person's word, and
     * one since takes from any client of theirs, a socket too, but not from a connection of its own; and turning a
     * workspace's listener for phones on or off where its host sets it (`network`).
     */
    Schema.Struct({ _tag: Schema.Literal('Forbidden'), why: OpenLiterals(['admin', 'goals', 'network'], 'unknown') }),
    /**
     * Something the call named isn't there any more: what it is, left out where the interface has no word for it; and,
     * for a task's file or a terminal, its path or its id (`name`).
     */
    Schema.Struct({ _tag: Schema.Literal('NotFound'), what: Schema.optional(Gone), name: Schema.optional(Schema.String) }),
    Schema.Struct({ _tag: Schema.Literal('TaskRefused'), why: TaskRefusal }),
    Schema.Struct({ _tag: Schema.Literal('ShipRefused'), why: ShipRefusal }),
    /**
     * A task's branch that can't merge here: why; the branch it would merge into, left out for the default branch; the
     * files in the way, by their path in the repository; and where none are named, what the runtime said it was about
     * (a file, a submodule, a branch).
     */
    Schema.Struct({
      _tag: Schema.Literal('CantMerge'),
      why: MergeRefusal,
      into: Schema.optional(Schema.String),
      files: Schema.Array(Schema.String),
      detail: Schema.String,
    }),
    /**
     * A task's work on its worker that didn't reach its code host, so nothing of it ships, merges or is pushed, nor its
     * folder removed, on the workspace's copy behind it: why, the worker by its name, and what git said there (`said`), the
     * host's own words where it refused.
     */
    Schema.Struct({
      _tag: Schema.Literal('NotInWorkspace'),
      why: NotInWorkspaceWhy,
      name: Schema.String,
      said: Schema.optional(Schema.String),
    }),
    /**
     * A pull request with nothing to open: why, and the files it concerns, by their paths (`paths`), which this
     * release's words list; and as a workspace of the release before listed them in words (`files`: a.ts, b.ts and 3 more),
     * which a client of that release says, kept for it.
     */
    Schema.Struct({
      _tag: Schema.Literal('NoChangeToOpen'),
      why: OpenRefusal,
      files: Schema.optional(Schema.String),
      paths: Schema.optional(Schema.Array(Schema.String)),
    }),
    /** What the person saw moved on before their press: the task's branch, its folder, or, left out, its pull request. */
    Schema.Struct({ _tag: Schema.Literal('ChangedSinceSeen'), what: Schema.optional(OpenLiterals(['branch', 'folder'], 'unknown')) }),
    /**
     * What the person posted, filed, turned on or ran that changed since the revision their window showed them: a review
     * draft (`review`), an issue draft (`issue`) or an automation the coordinator changed (`automation`). Nothing went: their
     * window shows it as it is now, for them to press again.
     */
    Schema.Struct({ _tag: Schema.Literal('DraftChanged'), what: OpenLiterals(['review', 'issue', 'automation'], 'unknown') }),
    /**
     * A task's folder that wasn't made, or put back, as the disk it goes on hasn't the room for it: what is free there,
     * and about what the folder needs with room to set it up and work in it, in bytes.
     */
    Schema.Struct({ _tag: Schema.Literal('NoRoom'), free: Schema.Number, needed: Schema.Number }),
    /** An agent is at work on the task already. */
    bare('SessionRunning'),
    /** The task has no agent at work to stop or tell. */
    bare('NoSession'),
    /** Nothing failed, and no connection was lost, to try again. */
    bare('RetryRefused'),
    /** The coordinator's view has nothing in it to clear. */
    bare('NothingToClear'),
    /** The message reached the agent before it could be taken back. */
    bare('AlreadyDelivered'),
    /** The call was answered already, or withdrawn. */
    bare('AttentionClosed'),
    /** An answer that leaves one of its questions unanswered. */
    bare('QuestionUnanswered'),
    /** An always answer by a scope the call didn't offer. */
    bare('AlwaysNotOffered'),
    /** Waiting for a usage limit's reset, where the agent didn't say when it resets. */
    bare('NothingToWaitFor'),
    /** Handing over a step that isn't waiting for its usage limit any more. */
    bare('NotHeld'),
    /** The project's rules changed since the change was read, which would lose the other. */
    bare('RulesChanged'),

    /** A folder opened as a project that isn't in a git repository: its path. */
    Schema.Struct({ _tag: Schema.Literal('NotARepository'), path: Schema.String }),
    /**
     * A folder Althar won't make a project's repository of: why, the folder by its name, and, where it says so, the folder
     * it is in (`in`, for one taken), how many files it has (`count`) and the repositories inside it (`names`).
     */
    Schema.Struct({
      _tag: Schema.Literal('FolderRefused'),
      why: FolderRefusal,
      folder: Schema.String,
      in: Schema.optional(Schema.String),
      count: Schema.optional(Schema.Number),
      names: Schema.optional(Schema.Array(Schema.String)),
    }),
    /** A repository that couldn't be cloned: why, the repository as its host names it, and the host by name (none for an address that isn't one). */
    Schema.Struct({ _tag: Schema.Literal('CloneRefused'), why: CloneRefusal, remote: Schema.String, host: Schema.String }),
    /** A project's repository that couldn't be put on a host: why, the repository there, and the host by name, where its words name it. */
    Schema.Struct({
      _tag: Schema.Literal('PublishRefused'),
      why: PublishRefusal,
      remote: Schema.String,
      host: Schema.optional(Schema.String),
    }),
    /** A new repository that can't be made where asked: a folder of its `name` is there, in the folder named `in`; or the project has no name for it. */
    Schema.Struct({
      _tag: Schema.Literal('RepositoryRefused'),
      why: OpenLiterals(['taken', 'no_name'], 'unknown'),
      name: Schema.optional(Schema.String),
      in: Schema.optional(Schema.String),
    }),
    /** A task in a project of several repositories that names none, or ones it doesn't have (`unknown`): the ones it has. */
    Schema.Struct({
      _tag: Schema.Literal('RepositoriesNeeded'),
      unknown: Schema.Array(Schema.String),
      choices: Schema.Array(Schema.String),
    }),
    /** A branch to work toward that a repository has neither on its remote nor here. */
    Schema.Struct({ _tag: Schema.Literal('BranchNotFound'), repository: Schema.String, branch: Schema.String }),
    Schema.Struct({ _tag: Schema.Literal('ProjectRefused'), why: ProjectRefusal }),
    /** An agent the workspace has none of, by the id asked for. */
    Schema.Struct({ _tag: Schema.Literal('UnknownAgent'), agentId: Schema.String }),
    /** A document the window asked for that isn't shown: not markdown, outside the task's worktrees, or too large. */
    Schema.Struct({ _tag: Schema.Literal('DocumentRefused'), why: OpenLiterals(['not_markdown', 'outside', 'too_large'], 'unknown') }),
    /**
     * A table the window asked for that isn't shown: not a CSV or TSV, outside the task's worktrees, too large, or one
     * that doesn't read as a table, from the line its row starts on (`line`).
     */
    Schema.Struct({
      _tag: Schema.Literal('TableRefused'),
      why: OpenLiterals(['not_table', 'outside', 'too_large', 'broken'], 'unknown'),
      line: Schema.optional(Schema.Int),
    }),
    /** An image sent with a message that isn't sent: why, and its name, where it had one. */
    Schema.Struct({ _tag: Schema.Literal('ImageRefused'), why: ImageRefusal, name: Schema.optional(Schema.String) }),
    /** A file or folder sent with a message that isn't sent: why, and its name, where Althar knows it. */
    Schema.Struct({ _tag: Schema.Literal('FileRefused'), why: FileRefusal, name: Schema.optional(Schema.String) }),
    /** A note that isn't kept: no words, too many, or the project's notes full; `most` is the workspace's limit for either. */
    Schema.Struct({
      _tag: Schema.Literal('NoteRefused'),
      why: OpenLiterals(['empty', 'long', 'full'], 'unknown'),
      most: Schema.optional(Schema.Int),
    }),
    /** A service Althar isn't connected to, by its name, where Althar knows it. */
    Schema.Struct({ _tag: Schema.Literal('NotConnected'), service: Schema.optional(Schema.String) }),
    /** A link given for an issue that is to something else: what, in its host's words (pull request, merge request). */
    Schema.Struct({ _tag: Schema.Literal('NotAnIssue'), what: Schema.String }),
    /** A command-line tool that isn't signed in to a host on the workspace's computer: which, its workspace says, naming its computer. */
    bare('CliSignedOut'),
    /** A command-line tool that didn't say in time whether it is signed in. */
    Schema.Struct({ _tag: Schema.Literal('CliUnanswered'), tool: Schema.String }),
    /** An address a command-line tool's sign-in isn't given to. */
    Schema.Struct({ _tag: Schema.Literal('CliElsewhere'), tool: Schema.String, address: Schema.String }),
    /** A token of another account than the one asked for: whose it is (`login`), and whose was asked for. */
    Schema.Struct({ _tag: Schema.Literal('OtherAccount'), login: Schema.String, expected: Schema.String }),
    /**
     * What a code host or tracker said no to: why, the service by name (The service, where Althar doesn't know it), and,
     * for a refusal its words quote (`forbidden`, `rejected`), the last line of what it said.
     */
    Schema.Struct({
      _tag: Schema.Literal('ConnectorFailed'),
      why: HostRefusal,
      service: Schema.String,
      said: Schema.optional(Schema.String),
    }),
    /**
     * A push its remote didn't take: why; the branch it follows (origin/main); what the remote said, for one it refused, or
     * the files it held back, for protected ones; the host by name, where Althar knows it; and the switches that would let
     * protected files go. Each as its words show it, with no secret in it.
     */
    Schema.Struct({
      _tag: Schema.Literal('PushRefused'),
      why: PushRefusal,
      remote: Schema.String,
      said: Schema.optional(Schema.String),
      host: Schema.optional(Schema.String),
      needs: Schema.optional(Schema.Array(RepositorySwitch)),
    }),
    /** A git command that failed: what git said only the workspace has, which its message says. */
    bare('GitFailed'),
    /** The workspace's computer has no git to run, and the system it runs (`on`), by which it gets one. */
    Schema.Struct({ _tag: Schema.Literal('GitMissing'), on: GitSystem }),
    /**
     * An account not signed out: still there (`staying`), with the command that signs it out (`line`); or about to be
     * removed, which its workspace says, naming its computer.
     */
    Schema.Struct({ _tag: Schema.Literal('SignOutFailed'), staying: Schema.Boolean, line: Schema.optional(Schema.String) }),
    Schema.Struct({ _tag: Schema.Literal('AccountRefused'), why: AccountRefusal }),
    /** An outward action whose earlier answer was lost, which doing again could do twice. */
    bare('OutwardUncertain'),
    /** An issue draft that can't change now: filed, discarded or being filed, or, left out, otherwise. */
    Schema.Struct({
      _tag: Schema.Literal('DraftClosed'),
      state: Schema.optional(OpenLiterals(['filed', 'discarded', 'filing'], 'unknown')),
    }),
    /** An issue with no title. */
    bare('DraftUntitled'),
    /** Changes to issues that can't change now: applied, discarded or being applied, or, left out, otherwise. */
    Schema.Struct({
      _tag: Schema.Literal('ChangesClosed'),
      state: Schema.optional(OpenLiterals(['applied', 'discarded', 'applying'], 'unknown')),
    }),
    /** A review draft that can't change now: posted, discarded or being posted, or, left out, otherwise. */
    Schema.Struct({
      _tag: Schema.Literal('ReviewDraftClosed'),
      state: Schema.optional(OpenLiterals(['posted', 'discarded', 'posting'], 'unknown')),
    }),
    /** What a review draft lacks to be kept or posted. */
    Schema.Struct({ _tag: Schema.Literal('ReviewDraftIncomplete'), missing: OpenLiterals(['verdict', 'summary', 'comment'], 'unknown') }),
    /** An allow rule for a command on another of the rules' lists: the command or its start (`exact`), and which list. */
    Schema.Struct({
      _tag: Schema.Literal('RuleOnAnotherList'),
      pattern: Schema.String,
      exact: Schema.Boolean,
      list: OpenLiterals(['ask', 'never'], 'unknown'),
    }),
    /** A record of Althar's own made twice by one id, for two different things. */
    bare('CommandIdReused'),
    /** An option an agent doesn't offer: the value asked for. */
    Schema.Struct({ _tag: Schema.Literal('OptionUnavailable'), value: Schema.String }),
    /** A lead still on its last turn. */
    bare('TurnInProgress'),
    /** The coordinator's agent, not signed in: by its name. */
    Schema.Struct({ _tag: Schema.Literal('CoordinatorUnavailable'), name: Schema.String }),
    /** The workspace's profile, in use by another copy of Althar. */
    bare('DatabaseInUse'),
    /** Not saved: the disk the workspace keeps its record on has no room left. */
    bare('DiskFull'),

    /**
     * A saved place in the workspace's history a client can't go on from: unconfirmed, the history moved while it was read,
     * another workspace's or a newer database's (`elsewhere`), not the history's now (`mismatch`), or older than it keeps.
     * A watch says it of one log as an event, and goes on with the others; it fails whole only for another workspace's places.
     */
    Schema.Struct({
      _tag: Schema.Literal('SnapshotRequired'),
      why: OpenLiterals(['unconfirmed', 'moved', 'elsewhere', 'mismatch', 'too_old'], 'unknown'),
    }),
    /** An action that failed in a way the workspace has no other words for. */
    bare('RequestFailed'),
    /** A connection to the workspace that closed under a call: refused by the client's own end of it. */
    bare('ConnectionClosed'),
    /**
     * An action's receipt that refuses it: its outcome unknown after the workspace stopped, not recorded, its command id not
     * one (`bad_id`) or used before for another, the action unencodable, or too many under way from the device.
     */
    Schema.Struct({
      _tag: Schema.Literal('CommandRefused'),
      why: OpenLiterals(['outcome_unknown', 'unrecorded', 'bad_id', 'unencodable', 'id_reused', 'too_many'], 'unknown'),
    }),
    /**
     * A device or connection the workspace turns away: it couldn't authenticate (a connection's, `connection_unauthenticated`),
     * it was revoked, its key is another device's, there are too many, it isn't registered (a connection that isn't,
     * `not_a_connection`), the workspace couldn't read its devices, or the list asked for isn't one (`bad_request`).
     */
    Schema.Struct({
      _tag: Schema.Literal('DeviceRefused'),
      why: OpenLiterals(
        [
          'unauthenticated',
          'connection_unauthenticated',
          'revoked',
          'key_taken',
          'too_many',
          'not_found',
          'not_a_connection',
          'unreadable',
          'bad_request',
        ],
        'unknown',
      ),
    }),
    /** A connection the workspace refused, or its private connection it couldn't open (`no_socket`). */
    Schema.Struct({ _tag: Schema.Literal('ConnectionRefused'), why: OpenLiterals(['refused', 'no_socket'], 'unknown') }),
    /**
     * Phones not let in or shut out as asked: the switch, or the certificate phones check, not saved; the port taken,
     * which its workspace says, naming its computer; or shut out but not saved, so they'd be let in again at a restart.
     */
    Schema.Struct({
      _tag: Schema.Literal('PhonesRefused'),
      why: OpenLiterals(['unsaved', 'certificate', 'port_taken', 'shut_unsaved'], 'unknown'),
    }),
    /** Reach this computer from anywhere not changed as asked: the switch, or this computer's relay key, not saved. */
    Schema.Struct({ _tag: Schema.Literal('RelayRefused'), why: OpenLiterals(['unsaved', 'key'], 'unknown') }),
    /** A pairing code that won't do: invalid, expired or used; too many active; or phones can't reach the workspace yet. */
    Schema.Struct({ _tag: Schema.Literal('PairingRefused'), why: OpenLiterals(['code', 'too_many', 'unreachable'], 'unknown') }),
    /**
     * An approval the workspace couldn't verify, as a phone's signature that fails; one not there any more; a security key
     * it couldn't register (`key_refused`); a challenge asked for another call, command or payload than the one sent
     * with it, or another device's (`mismatch`); or one asked for a call the device makes without one (`not_needed`).
     */
    Schema.Struct({
      _tag: Schema.Literal('ApprovalRefused'),
      why: OpenLiterals(['unverified', 'unavailable', 'key_refused', 'mismatch', 'not_needed'], 'unknown'),
    }),
    /** A call sent with an approval the workspace can't read: the phone asks for a challenge, and signs it (ADR-119). */
    Schema.Struct({ _tag: Schema.Literal('ApprovalRequired') }),
    /** A challenge expired, used already, or unknown, as after the workspace restarted: the phone asks for another. */
    Schema.Struct({ _tag: Schema.Literal('ApprovalExpired') }),
    /** What the call acts on changed since its challenge was made: the phone shows it as it is now and asks again. */
    Schema.Struct({ _tag: Schema.Literal('ApprovalStale'), revision: Schema.String }),
    /** The device has no approver the owner let approve, or it was revoked: approvals need turning on again. */
    Schema.Struct({ _tag: Schema.Literal('ApprovalNotEnrolled') }),
    /**
     * An approval key not enrolled, or an approver not changed: the enrollment expired, used or unknown (`enrollment`),
     * another device's (`other_device`); a device not paired with the workspace any more (`device`); a key that isn't
     * P-256 or a signature with it that fails (`proof`); a key another approver has (`key_taken`); an attestation that
     * doesn't verify or shows a key weaker than the workspace takes (`attestation`), or one the workspace can't verify
     * yet (`attestation_unavailable`); an approver not there (`not_found`) or revoked (`revoked`).
     */
    Schema.Struct({
      _tag: Schema.Literal('ApproverRefused'),
      why: OpenLiterals(
        ['enrollment', 'other_device', 'device', 'proof', 'key_taken', 'attestation', 'attestation_unavailable', 'not_found', 'revoked'],
        'unknown',
      ),
    }),
    /** A message refused while another tool has its conversation open: which, by the agent it is. */
    Schema.Struct({ _tag: Schema.Literal('OpenElsewhere'), agent: OpenLiterals(['claude_code', 'codex'], 'unknown') }),
    /** A workspace that takes no workers, takes them only by its operator's certificates, or whose workers' projects its operator sets. */
    Schema.Struct({ _tag: Schema.Literal('WorkersOff'), why: OpenLiterals(['none', 'certificates', 'operator'], 'unknown') }),
    /**
     * A worker not removed, updated, added or changed, or a file it couldn't give: why, in the words of what manages the
     * workspace's workers, which its workspace says.
     */
    Schema.Struct({
      _tag: Schema.Literal('WorkerRefused'),
      why: OpenLiterals(['not_removed', 'not_updated', 'not_added', 'not_changed', 'file_unread'], 'unknown'),
    }),
    /**
     * A worker not removed, by its name: at work on the workspace's tasks (`working`, how many), which Remove stops only where the
     * person says to; gone offline during a task (`stranded`), which it stops only once it is back; gone offline as it was
     * removed (`offline`), where the person wasn't told its tasks move as its last turn there left them; a task still on
     * its way to it (`arriving`); or one of the tasks on it (`kept`, by its title) that couldn't come back, with what its
     * move said (`problem`). In `kept` and `offline`, the tasks before it are back, and the worker and the rest stay.
     */
    Schema.Struct({
      _tag: Schema.Literal('WorkerRemoveRefused'),
      why: OpenLiterals(['working', 'stranded', 'kept', 'arriving', 'offline'], 'unknown'),
      name: Schema.String,
      count: Schema.optional(Schema.Int),
      task: Schema.optional(Schema.String),
      problem: Schema.optional(Schema.String),
    }),
    /**
     * A folder snapshot not made: an earlier one still downloading, the worker unavailable, staged files missing, the
     * checkout moved meanwhile, or none verified; or, which its workspace says, the workspace's copy behind or the worker's refusal.
     */
    Schema.Struct({
      _tag: Schema.Literal('FolderSnapshotRefused'),
      why: OpenLiterals(['downloading', 'unavailable', 'unstaged', 'moved', 'unverified', 'behind', 'worker_said'], 'unknown'),
    }),
    /**
     * A person's own agent connection not changed: one at work, not saved, not supported here, its parts not right, a
     * shell command for its path, modes that don't hold, one being checked, not saved yet; or blocked, which its workspace says.
     */
    Schema.Struct({
      _tag: Schema.Literal('AgentConnectionRefused'),
      why: OpenLiterals(['active', 'unsaved', 'unsupported', 'invalid', 'shell', 'modes', 'checking', 'not_saved', 'blocked'], 'unknown'),
    }),
    /** A goal refused: not a task's conversation, too long or empty, a task no longer open, or sent with attachments. */
    Schema.Struct({
      _tag: Schema.Literal('GoalRefused'),
      why: OpenLiterals(['not_task', 'length', 'closed', 'attachments'], 'unknown'),
    }),

    /**
     * Althar Cloud refused a change to the person's account, or couldn't be asked: why, and the handle its words name
     * where it was taken. `signed_out`: this computer isn't signed in any more; `confirm`: the person proves it is them
     * with a passkey first; `sign_in_again`: with no passkey, a sign-in from the last ten minutes is that proof;
     * `another_account`: asked of one account, while this computer has since signed in to another, so nothing was done.
     */
    Schema.Struct({
      _tag: Schema.Literal('CloudRefused'),
      why: OpenLiterals(
        [
          'unreachable',
          'signed_out',
          'name_malformed',
          'handle_malformed',
          'handle_taken',
          'picture_unreadable',
          'picture_too_large',
          'confirm',
          'sign_in_again',
          'sole_owner',
          'gone',
          'another_account',
          'refused',
        ],
        'unknown',
      ),
      handle: Schema.optional(Schema.String),
    }),
    /** The person's instructions not kept: longer than a set of them may be; `most` is the workspace's limit. */
    Schema.Struct({
      _tag: Schema.Literal('InstructionsRefused'),
      why: OpenLiterals(['long'], 'unknown'),
      most: Schema.optional(Schema.Int),
    }),
    /** A preset not kept: no task or parts said to keep, or another preset has its name. */
    Schema.Struct({
      _tag: Schema.Literal('PresetRefused'),
      why: OpenLiterals(['nothing_kept', 'name_taken'], 'unknown'),
      name: Schema.optional(Schema.String),
    }),
    /**
     * A change a task can't start or make as asked (a task is a conversation plus parts): why, with the change, the
     * repository, the repositories it has, a branch, a preset or the worker's limit its words name. One the merge line
     * refused (`merge_line`) is said in its words, which its workspace says.
     */
    Schema.Struct({
      _tag: Schema.Literal('ChangeRefused'),
      why: OpenLiterals(
        [
          'queue_held',
          'task_gone',
          'merge_line',
          'unnamed',
          'no_worktree',
          'no_repository',
          'name_taken',
          'nothing_below',
          'nothing_waited',
          'stacks_and_waits',
          'branch_taken',
          'worker_repositories',
          'review_stays',
          'review_from_pull_request',
          'no_reviewer_model',
        ],
        'unknown',
      ),
      name: Schema.optional(Schema.String),
      repository: Schema.optional(Schema.String),
      repositories: Schema.optional(Schema.Array(Schema.String)),
      branch: Schema.optional(Schema.String),
      count: Schema.optional(Schema.Int),
      most: Schema.optional(Schema.Int),
    }),
    /** A choice about the review after a merge that can't be made now. */
    Schema.Struct({
      _tag: Schema.Literal('MergeReviewRefused'),
      why: OpenLiterals(['none_waiting', 'no_lead', 'task_gone', 'no_reviewer', 'saved_waiting', 'merged'], 'unknown'),
    }),
    /** A skill not installed: skills off in the workspace, or a source that isn't a GitHub repository. */
    Schema.Struct({
      _tag: Schema.Literal('SkillRefused'),
      why: OpenLiterals(['off', 'not_github'], 'unknown'),
      source: Schema.optional(Schema.String),
    }),
    /**
     * An MCP server not added or removed: why, with the server's name, the agents that have one of it, or the variable's
     * or header's name not one. Where an agent's file wasn't changed (`unchanged`), its workspace says why in its own words.
     */
    Schema.Struct({
      _tag: Schema.Literal('ServerRefused'),
      why: OpenLiterals(
        [
          'not_read',
          'not_in_repository',
          'not_had',
          'unchanged',
          'no_agent',
          'bad_name',
          'althar',
          'nowhere',
          'both',
          'scheme',
          'arguments',
          'variables',
          'headers',
          'bad_variable',
          'bad_header',
          'taken',
        ],
        'unknown',
      ),
      name: Schema.optional(Schema.String),
      agents: Schema.optional(Schema.Array(Schema.String)),
    }),
    /** A turn not undone: why, and the files it concerns, which its words list. */
    Schema.Struct({
      _tag: Schema.Literal('UndoRefused'),
      why: OpenLiterals(
        [
          'stop_first',
          'not_undoable',
          'busy',
          'shared_folder',
          'unread',
          'no_checkpoint',
          'incomplete_checkpoint',
          'folders_moved',
          'edited_between',
          'changed',
          'outside',
          'folder_changed',
          'file_changed',
          'unchecked',
          'branch_changed',
          'edited',
          'staged',
          'link',
          'unrestored',
          'interrupted_branch',
          'interrupted_files',
        ],
        'unknown',
      ),
      files: Schema.Array(Schema.String),
    }),
    /**
     * A branch the person asked for that wasn't made: why, with the repository, the branch, where it would be (`where`,
     * as the host names it) and what the host or git said (`said`), for one it didn't take.
     */
    Schema.Struct({
      _tag: Schema.Literal('BranchRefused'),
      why: OpenLiterals(['no_clone', 'bad_name', 'not_connected', 'unreachable', 'branches_unread', 'unread', 'not_taken'], 'unknown'),
      repository: Schema.optional(Schema.String),
      branch: Schema.optional(Schema.String),
      where: Schema.optional(Schema.String),
      said: Schema.optional(Schema.String),
    }),
    /** A task's screenshots not posted: a picture no longer kept, by its caption, every one left out, none yet, or a host that takes none. */
    Schema.Struct({
      _tag: Schema.Literal('ScreenshotsRefused'),
      why: OpenLiterals(['unkept', 'all_left_out', 'none', 'no_pictures'], 'unknown'),
      caption: Schema.optional(Schema.String),
      service: Schema.optional(Schema.String),
      noun: Schema.optional(Schema.String),
    }),
    /**
     * A pull request not attached to a task: why, with the pull request by its name (GitHub PR #12), its state, its
     * branch, where it is (`path`), where the task pushes (`pushes`), the task in the way (`task`), the files it concerns
     * by their paths, the repositories the task changes, and what its host said, for one it refused.
     */
    Schema.Struct({
      _tag: Schema.Literal('AttachRefused'),
      why: OpenLiterals(
        [
          'task_closed',
          'link_unconnected',
          'not_a_pull_request',
          'other_repository',
          'no_number',
          'repository_unconnected',
          'several',
          'not_there',
          'host_said',
          'closed',
          'unplaced',
          'fork_gone',
          'edits_disabled',
          'cant_push',
          'elsewhere',
          'followed',
          'sent_to',
          'unfetched',
          'branch_taken',
          'lead_working',
          'uncommitted',
          'conflicts',
        ],
        'unknown',
      ),
      name: Schema.optional(Schema.String),
      state: Schema.optional(Schema.String),
      branch: Schema.optional(Schema.String),
      path: Schema.optional(Schema.String),
      pushes: Schema.optional(Schema.String),
      task: Schema.optional(Schema.String),
      files: Schema.optional(Schema.Array(Schema.String)),
      repositories: Schema.optional(Schema.Array(Schema.String)),
      said: Schema.optional(Schema.String),
    }),
    /**
     * A review of a pull request not started or run: why, with the pull request by its name, its state, where it is
     * (`path`), the repositories on a connected host, and what its host or git said (`said`).
     */
    Schema.Struct({
      _tag: Schema.Literal('ReviewRefused'),
      why: OpenLiterals(
        [
          'link_unconnected',
          'not_a_pull_request',
          'other_repository',
          'no_number',
          'repository_unconnected',
          'several',
          'not_there',
          'host_said',
          'unsupported',
          'closed',
          'unfetched',
          'head_moved',
          'no_agent',
          'settled',
          'nothing_to_run',
          'copy_elsewhere',
          'nothing_runs',
        ],
        'unknown',
      ),
      name: Schema.optional(Schema.String),
      state: Schema.optional(Schema.String),
      path: Schema.optional(Schema.String),
      repositories: Schema.optional(Schema.Array(Schema.String)),
      said: Schema.optional(Schema.String),
    }),
    /**
     * Running the project, a branch or a pull request as asked, or keeping how it runs, that can't be: why, with the
     * repository named or those it has (in the project, or in the task: `task`), what was asked to run, the worker, the
     * branch or pull request (`on`) and the port. What names the workspace's computer, and what a worker or a fetch said, its
     * workspace says.
     */
    Schema.Struct({
      _tag: Schema.Literal('LaunchRefused'),
      why: OpenLiterals(
        [
          'no_repository_named',
          'branch_in_worktree',
          'aside',
          'project_not_here',
          'task_not_here',
          'runnable_gone',
          'repository_not_here',
          'task_repository_not_here',
          'no_way_to_run',
          'worker_old',
          'worker_refused',
          'worker_taken',
          'worker_said',
          'project_removed',
          'other_repository',
          'unfetched',
          'none_to_keep',
          'which_repository',
          'none_to_run_in',
          'which_repository_in',
          'preview_stopped',
          'preview_unreached',
          'worker_no_task',
          'no_worktree_for_worker',
          'worker_no_terminals',
          'project_off_computer',
          'task_off_computer',
        ],
        'unknown',
      ),
      repository: Schema.optional(Schema.String),
      repositories: Schema.optional(Schema.Array(Schema.String)),
      task: Schema.optional(Schema.Boolean),
      runnable: Schema.optional(Schema.String),
      worker: Schema.optional(Schema.String),
      on: Schema.optional(Schema.String),
      port: Schema.optional(Schema.Int),
    }),
    /**
     * Where a task runs, that can't be as asked: why, as a worker's own check or the task's plan finds it, with the
     * worker by name (`name`), how many repositories and the most it takes, its free disk, the lead's model, what its
     * sandbox or agent said (`problem`), and where the workspace is (`workspace`). One whose work couldn't come back its workspace says.
     * Moved to Local while it runs on a worker (`on_worker`): it moves to the workspace first. Its worker connected but its work
     * not come back (`kept_there`): it stays there with it, whatever the person said of its last turn, and `problem` says why.
     * A worker that can't fetch the project's repository from its code host (`fetch`): which (`repository`), from where
     * (`host`), what git said there (`problem`), and the commands that sign its git in, where the host has them (`signIn`).
     */
    Schema.Struct({
      _tag: Schema.Literal('PlacementRefused'),
      why: OpenLiterals(
        [
          'aside',
          'none_free',
          'started',
          'not_under_way',
          'not_brought_back',
          'close_failed',
          'update_workspace',
          'workspace',
          'review',
          'local',
          'lead',
          'repositories',
          'gone',
          'busy',
          'full',
          'agent',
          'signed_out',
          'unchecked',
          'agent_starts',
          'sandbox',
          'disk',
          'git',
          'model',
          'on_worker',
          'kept_there',
          'fetch',
        ],
        'unknown',
      ),
      name: Schema.optional(Schema.String),
      count: Schema.optional(Schema.Int),
      most: Schema.optional(Schema.Int),
      freeMib: Schema.optional(Schema.Number),
      model: Schema.optional(Schema.String),
      problem: Schema.optional(Schema.String),
      workspace: Schema.optional(Schema.String),
      repository: Schema.optional(Schema.String),
      host: Schema.optional(Schema.String),
      signIn: Schema.optional(Schema.Array(Schema.String)),
    }),
  ],
  'Unknown',
)
export type ErrorCode = typeof ErrorCode.Type

/** One code, by its name, as a client reads it. */
export type CodeOf<T extends ErrorCode['_tag']> = Extract<ErrorCode, { readonly _tag: T }>

/** A code with the fallbacks a client reads a code or a fact it doesn't know as taken out: what can be sent. */
type Sent<C> = C extends unknown ? { readonly [K in keyof C]: Exclude<C[K], 'unknown'> } : never

/** A code as a workspace or a client sends it: a member the contract lists, with facts it lists, never what a client made of one it didn't know. */
export type SentCode = Sent<Exclude<ErrorCode, { readonly _tag: 'Unknown' }>>

/**
 * A code as a client reads it in an error: one that doesn't read, as a known one with facts of another shape, is one
 * it doesn't know. A code never costs a client the error it comes in, which it says by its message.
 */
export const HeardCode = ErrorCode.pipe(Schema.catchDecoding(() => Effect.succeed(Option.some({ _tag: 'Unknown' as const }))))
