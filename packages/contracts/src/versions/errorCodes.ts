import { Effect, Option, Schema } from 'effect'

import { OpenLiterals, OpenUnion } from './open'

/*
 * What went wrong, as a code (docs/plans/refactor.md, 3.6). An ApiError says it twice: by `reason`, the runtime's
 * tag for it, and `message`, its words, which a client already released reads and shows as they are; and by `code`, a
 * stable name with the facts its words need, which a client of this release says in its own words (words/errorWords.ts),
 * so what it shows is its own release's, whatever release its home is. Each code is a struct told apart by `_tag`.
 * The set is open: a code a newer home adds reads as `Unknown`, and a fact of a known code that a client doesn't
 * know (a why) as `unknown`; a client says either by the home's message. A code that doesn't read at all, as one
 * whose facts are of another shape, reads as `Unknown` too: it costs a client the code's words, never the error.
 */

/** Why a task wasn't changed as asked, as the runtime's TaskRefused says it. */
const TaskRefusal = OpenLiterals(
  ['merged', 'branch_gone', 'abandoned', 'no_title', 'title_too_long', 'folder_in_use', 'folder_in_way', 'no_lead', 'pull_open'],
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

/** Why a task has no pull request to open: at work, settled, one open, nothing new, changes not committed, or conflicts. */
const OpenRefusal = OpenLiterals(['working', 'settled', 'opened', 'nothing', 'uncommitted', 'conflicts'], 'unknown')

/**
 * What isn't there any more, by the word the interface names it with (docs/glossary.md): a `call` is a request for
 * the person's attention, a `message` an item of a thread, a `worktree` a task's. A push with no `remote` to go to and
 * a model no account the project uses offers (`offered_model`) are said their own way.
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
  ],
  'unknown',
)

/** A code whose words need no fact: its name says it all. */
const bare = <const T extends string>(tag: T) => Schema.Struct({ _tag: Schema.Literal(tag) })

export const ErrorCode = OpenUnion(
  '_tag',
  [
    /**
     * A client and a home of different major versions: the one the home serves (`runtimeVersion`), and the one the
     * client said it speaks, left out where it said none. The same where the client refuses its home as it connects.
     * Read by clients of every major version, as they refuse each other, so its fields stay as they are, whatever
     * `API_VERSION` says: changed, a client of another major would say it by the home's message, not its own words.
     */
    Schema.Struct({
      _tag: Schema.Literal('ApiVersionMismatch'),
      runtimeVersion: Schema.Int,
      clientVersion: Schema.optional(Schema.Int),
    }),
    /** A call the client's home doesn't have, being of an older release: refused by the client before it went. */
    Schema.Struct({ _tag: Schema.Literal('HomeLacks'), call: Schema.String }),
    /** A call a window on another computer doesn't make on its home: refused by the window before it went. */
    Schema.Struct({ _tag: Schema.Literal('HomeKeeps'), call: Schema.String }),
    /**
     * A call that needs the person's own window: one a socket may not make (`socket`), or a tracker a socket set up,
     * whose links to projects stay with the person (`trackers`).
     */
    Schema.Struct({ _tag: Schema.Literal('PersonRequired'), why: OpenLiterals(['socket', 'trackers'], 'unknown') }),
    /**
     * A call only some of the person's clients make: pairing and removing devices, only their own clients (`admin`);
     * setting a goal (`goals`), which a home before 1 Dec 2026 took only from a client that gives the person's word, and
     * one since takes from any client of theirs, a socket too, but not from a connection of its own.
     */
    Schema.Struct({ _tag: Schema.Literal('Forbidden'), why: OpenLiterals(['admin', 'goals'], 'unknown') }),
    /** Something the call named isn't there any more: what it is, left out where the interface has no word for it. */
    Schema.Struct({ _tag: Schema.Literal('NotFound'), what: Schema.optional(Gone) }),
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
    /** A pull request with nothing to open: why, and the files it concerns as the runtime lists them (a.ts, b.ts and 3 more). */
    Schema.Struct({ _tag: Schema.Literal('NoChangeToOpen'), why: OpenRefusal, files: Schema.optional(Schema.String) }),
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
  ],
  'Unknown',
)
export type ErrorCode = typeof ErrorCode.Type

/** A code with the fallbacks a client reads a code or a fact it doesn't know as taken out: what can be sent. */
type Sent<C> = C extends unknown ? { readonly [K in keyof C]: Exclude<C[K], 'unknown'> } : never

/** A code as a home or a client sends it: a member the contract lists, with facts it lists, never what a client made of one it didn't know. */
export type SentCode = Sent<Exclude<ErrorCode, { readonly _tag: 'Unknown' }>>

/**
 * A code as a client reads it in an error: one that doesn't read, as a known one with facts of another shape, is one
 * it doesn't know. A code never costs a client the error it comes in, which it says by its message.
 */
export const HeardCode = ErrorCode.pipe(Schema.catchDecoding(() => Effect.succeed(Option.some({ _tag: 'Unknown' as const }))))
