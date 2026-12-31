import { Schema } from 'effect'

import { BoardCall, BoardTask, Cursor, DraftLeft, ProjectSummary, ThreadItem } from '../api/shared'
import { KnownArray, KnownOrNull, OpenLiterals } from '../versions/open'

/*
 * Objects on the feed (docs/plans/sync.md, Phase 1): what a screen is made of, as the workspace made it, sent with the change
 * that moved it to a watch that asked for its kind. The workspace makes each once, on its readers, however many watch, and a
 * watch that asked for none gets none and reads again as before. A change can move more than one: a task's moves its
 * card and its project's counts, a message's input its items. Each goes with the last change of a batch that moved
 * it, as its newest, once: several changes to one object in a batch don't send it twice.
 *
 * Each says where the workspace's one order stood as it was made (`at`): it shows every change up to there, and may show
 * some after. Of an object and a read of the same thing, a client keeps whichever is newer by `at`, a read being as new
 * as the cursor it was made at, and of two objects the one with the higher `at`. A card can come with a change whose
 * cursor is past its `at`: the workspace works a card out from the changes before it, then says it moved.
 */

/** The kinds of object a workspace makes: a task's card, a thread's item, a project as listed. A newer workspace may make more. */
export const OBJECT_KINDS = ['card', 'item', 'project'] as const
export type ObjectKind = (typeof OBJECT_KINDS)[number]

/**
 * What a watch asks to be sent with each change: objects of these kinds, and of a thread's items those of the threads it
 * follows, where a screen holds them. To follow others, a client opens a new watch from where it stands and closes this.
 */
export const ObjectsWanted = Schema.Struct({
  kinds: Schema.Array(Schema.String).check(Schema.isMaxLength(16)),
  /** The threads whose items it wants. */
  threads: Schema.optional(Schema.Array(Schema.String).check(Schema.isMaxLength(200))),
})
export type ObjectsWanted = typeof ObjectsWanted.Type

/**
 * A task's card as Home and its board show it, with the calls it waits on and where it shows, which the workspace's rule
 * says; or, by the project's id, the project's own calls, which wait in its coordinator's conversation. Another task it
 * names as it waits (who holds the places, who works Local, whose checkout it waits for) is named by id alone, its
 * title empty: a client shows the title of a card it may see. What differs by the computer it is on is apart (`here`).
 */
export const CardObject = Schema.Struct({
  kind: Schema.Literal('card'),
  /** The task's id; for a project's own calls, the project's. */
  id: Schema.String,
  projectId: Schema.String,
  /** Where the workspace's one order stood as it was made: of it and a read, or of two, a client keeps the newer by it. */
  at: Cursor,
  /** The task as its board shows it; null for a project's own calls. */
  task: Schema.NullOr(BoardTask),
  /** The calls it waits on: the task's, or the project's own. */
  calls: KnownArray('kind', [BoardCall]),
  /** Home shows it (the workspace's `onHome`). */
  onHome: Schema.Boolean,
  /** Settled: among its board's settled cards, rather than its open ones. */
  settled: Schema.Boolean,
  /**
   * When the clock alone moves it next: a rule it was worked out by turns then (a question asked long enough, a plan
   * about to start), and the card reads otherwise. Null where nothing it read turns on the time.
   */
  turnsAt: Schema.NullOr(Schema.String),
  /**
   * What is so on the computer the workspace runs on, which a card everyone shares doesn't say: the task working Local there
   * that it would wait for, where its plan can still say so, by id; null where Local is free. Absent where the card says
   * nothing of it.
   */
  here: Schema.optional(Schema.Struct({ deviceId: Schema.String, localTaken: Schema.NullOr(Schema.Struct({ taskId: Schema.String })) })),
  /**
   * A project's own card: the issue drafts its settled tasks left unfiled, the most recently settled task's first, which
   * wait at the end of its coordinator's conversation and hold no task in Needs you. Absent where none waits, and from a
   * workspace before them.
   */
  drafts: Schema.optional(Schema.Array(DraftLeft)),
})
export type CardObject = typeof CardObject.Type

/** A thread's item, as its page shows it. */
export const ItemObject = Schema.Struct({
  kind: Schema.Literal('item'),
  id: Schema.String,
  threadId: Schema.String,
  at: Cursor,
  /** Null, to a client, for one of a kind it doesn't know, which it can't show. */
  item: KnownOrNull('kind', ThreadItem.members),
})
export type ItemObject = typeof ItemObject.Type

/** A project as the projects list it, with how many tasks it has settled, which its board counts. */
export const ProjectObject = Schema.Struct({
  kind: Schema.Literal('project'),
  id: Schema.String,
  at: Cursor,
  project: ProjectSummary,
  settledTotal: Schema.Int,
})
export type ProjectObject = typeof ProjectObject.Type

/**
 * An object that no longer shows: a task gone, or with no card; an item hidden, taken back or gone; a project archived
 * or removed. A client lets it go.
 */
export const GoneObject = Schema.Struct({
  kind: Schema.Literal('gone'),
  of: OpenLiterals(OBJECT_KINDS, 'unknown'),
  id: Schema.String,
  at: Cursor,
})
export type GoneObject = typeof GoneObject.Type

/** An object as a workspace sends it. */
export const FeedObject = Schema.Union([CardObject, ItemObject, ProjectObject, GoneObject])
export type FeedObject = typeof FeedObject.Type

/** The objects a change moved, as a client reads them: one of a kind it doesn't know is passed over. */
export const FeedObjects = KnownArray('kind', FeedObject.members)
