import type {
  CardObject,
  CollectionAsk,
  CollectionKey,
  CollectionPlace,
  CollectionRead,
  CollectionsRead,
  FeedObject,
  HeardEvent,
  ItemObject,
  ProjectObject,
} from '@althar/contracts'

import type { Edit, KeptObject } from '../../src'
import { boardTask, listedProject, message, taskCard, wordsOf } from '../../src/testing'

/*
 * Objects and events as a workspace sends them, in its shape, for the store's own tests.
 */

/** A place's checkpoint, as a change's at that cursor has it (`changed`). */
export const checkpointOf = (n: number) => n.toString(16).padStart(32, '0')
const hex = checkpointOf

export const HOME = `home_${hex(1)}`
export const PROJECT = `proj_${hex(2)}`
export const OTHER = `proj_${hex(3)}`
export const THREAD = 'thread_a'
export const commandOf = (n: number) => `cmd_${hex(n)}`

export const card = (
  id: string,
  at: number,
  more: { readonly projectId?: string; readonly title?: string; readonly createdAt?: string; readonly settledAt?: string } = {},
): CardObject =>
  taskCard({
    projectId: more.projectId ?? PROJECT,
    at,
    task: boardTask({
      id,
      threadId: `thread_${id}`,
      title: more.title ?? id,
      createdAt: more.createdAt ?? `2026-01-01T00:00:${id.slice(-2).padStart(2, '0')}.000Z`,
      settledAt: more.settledAt ?? null,
    }),
  })

export const item = (
  id: string,
  sequence: number,
  at: number,
  more: { readonly threadId?: string; readonly text?: string; readonly withdrawn?: boolean } = {},
): ItemObject => message({ id, threadId: more.threadId ?? THREAD, sequence, at, text: more.text ?? id, withdrawn: more.withdrawn ?? false })

export const project = (
  id: string,
  at: number,
  more: { readonly name?: string; readonly coordinator?: string; readonly settledTotal?: number } = {},
): ProjectObject =>
  listedProject({ id, at, name: more.name ?? id, coordinatorThreadId: more.coordinator ?? null, settledTotal: more.settledTotal ?? 0 })

export const gone = (of: 'card' | 'item' | 'project', id: string, at: number): FeedObject => ({ kind: 'gone', of, id, at })

/** A change on a log: by default a task's card's, on the project's log, at its own place there. */
export const changed = (
  cursor: number,
  more: {
    readonly log?: string
    readonly sequence?: number
    readonly aggregateType?: string
    readonly aggregateId?: string
    readonly projectId?: string | null
    readonly threadId?: string | null
    readonly objects?: ReadonlyArray<FeedObject>
    readonly command?: string
  } = {},
): HeardEvent => ({
  _tag: 'Changed',
  cursor,
  log: more.log ?? more.projectId ?? PROJECT,
  sequence: more.sequence ?? cursor,
  checkpoint: hex(cursor),
  aggregateType: more.aggregateType ?? 'card',
  aggregateId: more.aggregateId ?? 'task_01',
  projectId: more.projectId === undefined ? PROJECT : more.projectId,
  threadId: more.threadId ?? null,
  ...(more.objects === undefined ? {} : { objects: more.objects }),
  ...(more.command === undefined ? {} : { command: more.command }),
})

/** A message said on the thread, and its item, as the feed sends it to a watch that follows the thread. */
export const said = (
  cursor: number,
  one: ItemObject,
  more: { readonly command?: string; readonly sent?: boolean; readonly sequence?: number } = {},
) =>
  changed(cursor, {
    ...(more.sequence === undefined ? {} : { sequence: more.sequence }),
    aggregateType: 'user_input',
    aggregateId: one.id,
    threadId: one.threadId,
    ...(more.sent === false ? {} : { objects: [one] }),
    ...(more.command === undefined ? {} : { command: more.command }),
  })

/** An answer to a read, at a cursor, with every log where it stood. */
export const answer = (cursor: number, collections: ReadonlyArray<CollectionRead>): CollectionsRead => ({
  cursor,
  positions: { workspaceId: HOME, logs: [{ log: PROJECT, sequence: cursor, checkpoint: cursor === 0 ? null : hex(cursor) }] },
  collections,
})

export const range = (
  members: ReadonlyArray<FeedObject>,
  more: { readonly from?: ReadonlyArray<string | number> | null; readonly version?: number | null; readonly log?: string | null } = {},
): CollectionRead => ({
  _tag: 'Range',
  members,
  from: more.from ?? null,
  version: more.version ?? null,
  log: more.log === undefined ? PROJECT : more.log,
})

export const ITEMS: CollectionAsk = { key: { of: 'items', threadId: THREAD } }
export const OPEN: CollectionAsk = { key: { of: 'open', projectId: PROJECT } }
export const SETTLED: CollectionAsk = { key: { of: 'settled', projectId: PROJECT } }
export const PROJECTS: CollectionAsk = { key: { of: 'projects' } }

/** What moved in a collection since a change, as a client asks it. */
export const since = (key: CollectionKey, cursor: number, version: number | null): CollectionAsk => ({ key, since: { cursor, version } })
/** An older page of a collection, before a place. */
export const before = (key: CollectionKey, place: CollectionPlace): CollectionAsk => ({ key, before: place })

/** A press that renames a card, over whatever the workspace last said of it. */
export const renaming = (id: string, title: string): Edit => ({
  kind: 'card',
  id,
  to: (synced: KeptObject | undefined) =>
    synced?.kind === 'card' && synced.task !== null ? { ...synced, task: { ...synced.task, title } } : null,
})

/** A press that sends a message, shown on its way as the item it makes; tied to the workspace's own by its words, where asked. */
export const sending = (one: ItemObject, byWords = false): Edit => ({
  kind: 'item',
  id: one.id,
  to: () => one,
  made: byWords ? { madeAs: (object) => object.kind === 'item' && wordsOf(object) === wordsOf(one) } : true,
})

export const titles = (members: ReadonlyArray<FeedObject>) =>
  members.map((member) => (member.kind === 'card' ? member.task?.title : member.id))
