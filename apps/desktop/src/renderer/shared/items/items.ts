import type { AttachedFile, ConversationView, LineComment, Picture, ThreadItem } from '@althar/contracts'
import { notifyManager } from '@tanstack/react-query'
import { words } from '@althar/words'

import { text as imagesText } from './images'
import type { Streamed } from '../thread/thread'

/* A thread's items as a window holds them: read a page at a time, and changed one by one. */

/** What went with a queued message, in words: "2 images", "1 file", "1 image, 2 files". */
const attachedText = (images: number, files: number) =>
  words.app.conversation.items.attached([
    ...(images === 0 ? [] : [imagesText.attached(images)]),
    ...(files === 0 ? [] : [words.app.conversation.items.attachedFiles(files)]),
  ])

/** The ids the window gives what the person sent until the store's copy arrives. */
const SENDING = 'sending:'
let sent = 0

/** One of the window's own copies of what the person sent. */
export const isSending = (id: string) => id.startsWith(SENDING)

/**
 * A message keeps its motion identity when the store replaces the optimistic
 * copy. Only a replaced copy needs an entry: every other item's identity is
 * its own id, made the same way each time.
 */
const moves = new Map<string, string>()
export const messageMove = (item: ThreadItem): string => moves.get(item.id) ?? `message:${item.id}`
// The window's idle-send guess follows the message when the store's copy replaces it.
const reading = new Set<string>()
export const releaseSending = (id: string) => reading.delete(`message:${id}`)
export const locallyReading = (item: ThreadItem) => reading.has(messageMove(item))
/** Release the guess and update the held items, so the window redraws even when the runtime head is unchanged. */
export const releasedReadings = (items: ReadonlyArray<ThreadItem>, moves: ReadonlyArray<string>): ReadonlyArray<ThreadItem> => {
  for (const move of moves) reading.delete(move)
  return items.map((item) =>
    moves.includes(messageMove(item)) && item.kind === 'user_message' && item.input !== null && item.input.claimed !== true
      ? { ...item, input: { ...item.input, claimed: false } }
      : item,
  )
}

/** Whether a locally sent first message can be starting this thread's absent session. */
export const readingLocallyOf = (session: { readonly turnRunning: boolean } | null, accepting?: 'now' | 'queued', kept = false) =>
  session === null && accepting === 'now' && !kept

/** A message the window shows the moment it is sent, after what it holds, until the store's copy arrives. */
export const sending = (
  items: ReadonlyArray<ThreadItem>,
  message: {
    readonly text: string
    readonly queued: boolean
    readonly interrupting: boolean
    /** Some of its words were dictated. */
    readonly dictated?: boolean
    /** The images sent with it. */
    readonly pictures?: ReadonlyArray<Picture>
    /** The files and folders sent with it. */
    readonly files?: ReadonlyArray<AttachedFile>
    /** Its comments on lines of the diff (decisions: desktop-app § Comments on the diff). */
    readonly comments?: ReadonlyArray<LineComment>
  },
): { readonly id: string; readonly items: ReadonlyArray<ThreadItem> } => {
  sent += 1
  const id = `${SENDING}${sent}`
  if (!message.queued) reading.add(`message:${id}`)
  const item: ThreadItem = {
    id,
    kind: 'user_message',
    sequence: (items.at(-1)?.sequence ?? 0) + 0.5,
    agentId: null,
    createdAt: new Date().toISOString(),
    content: {
      text: message.text,
      links: [],
      pictures: message.pictures ?? [],
      files: message.files ?? [],
      ...(message.comments === undefined || message.comments.length === 0
        ? {}
        : { comments: message.comments.map((comment, index) => ({ id: `${id}:${index}`, ...comment })) }),
    },
    input: {
      state: message.queued ? 'queued' : 'delivered',
      interrupting: message.interrupting,
      ...(message.dictated === true ? { dictated: true } : {}),
    },
  }
  return { id, items: [...items, item] }
}

/**
 * A send that failed: its copy goes. Where the store's copy of another send
 * with the same words took its place already, that other one's copy goes
 * instead, so what shows is what was sent.
 */
export const unsent = (items: ReadonlyArray<ThreadItem>, id: string, text: string): ReadonlyArray<ThreadItem> => {
  releaseSending(id)
  if (items.some((item) => item.id === id)) return items.filter((item) => item.id !== id)
  const other = items.find((item) => isSending(item.id) && item.kind === 'user_message' && item.content.text === text)
  return other === undefined ? items : items.filter((item) => item.id !== other.id)
}

/**
 * Whether a place in the coordinator's thread is in the view the window shows, by its mark: a whole view takes every place; a
 * cleared one those from the mark on, and, with the earlier conversation open, those before it.
 */
export const placedInView = (view: ConversationView, sequence: number): boolean =>
  view.from === null || (view.earlierOpen ? sequence < view.from : sequence >= view.from)

/** Whether an item belongs in that view. An item the window holds already (a card carried in from before the mark) always does, to be kept up to date. */
export const inView = (view: ConversationView, held: ReadonlyArray<ThreadItem>, item: ThreadItem): boolean =>
  placedInView(view, item.sequence) || held.some((one) => one.id === item.id)

/** Items by id, oldest first: what arrives replaces what was there, and the store's copy of a message, the window's. */
export const mergeItems = (current: ReadonlyArray<ThreadItem>, incoming: ReadonlyArray<ThreadItem>): ReadonlyArray<ThreadItem> => {
  const byId = new Map(current.map((item) => [item.id, item]))
  for (const item of incoming) {
    const previous = byId.get(item.id)
    if (previous !== undefined && item.kind === 'user_message') moves.set(item.id, messageMove(previous))
    // A message new to the window, said since the copy was made (not an older page read), takes the copy's place.
    if (item.kind === 'user_message' && !byId.has(item.id)) {
      const copy = [...byId.values()].find(
        (held) =>
          isSending(held.id) &&
          held.kind === 'user_message' &&
          held.content.text === item.content.text &&
          item.sequence > held.sequence - 1,
      )
      if (copy !== undefined) {
        moves.set(item.id, messageMove(copy))
        byId.delete(copy.id)
      }
    }
    if (item.kind === 'user_message' && item.input?.state !== 'queued') reading.delete(messageMove(item))
    byId.set(item.id, item)
  }
  return [...byId.values()].toSorted((a, b) => a.sequence - b.sequence)
}

/**
 * An item that can't change any more: a tool call that completed or failed,
 * a message delivered (or never queued), a plan with every entry done, a
 * task settled, a question answered or withdrawn, a run or a setup ended, an issue
 * draft filed or discarded, changes to issues applied or discarded, a review draft posted or discarded, a push the lead
 * asked for pushed, asked again or closed, an automation deleted or its ask answered, a merge line's card with every pull request merged. What an agent
 * said, a notice, a step's result, pictures shown and what arrived from outside
 * are settled once written.
 */
export const settled = (item: ThreadItem): boolean => {
  switch (item.kind) {
    case 'tool_call':
      return item.content.status === 'completed' || item.content.status === 'failed'
    case 'user_message':
      return item.input?.state !== 'queued'
    case 'plan':
      return item.content.entries.every((entry) => entry.status === 'completed')
    case 'task':
      return item.content.phase === 'settled'
    case 'question':
      return item.content.state !== 'open'
    case 'run':
    case 'setup':
      return item.content.ended !== null
    case 'issue_draft':
      return item.content.state === 'filed' || item.content.state === 'discarded'
    case 'issue_changes':
      return item.content.state === 'applied' || item.content.state === 'discarded'
    case 'review_draft':
      return item.content.state === 'posted' || item.content.state === 'discarded'
    case 'push_request':
    case 'task_ask':
      return item.content.state !== 'open'
    case 'automation':
      return item.content.state === 'deleted' || item.content.ask?.done === true
    case 'setting':
      return item.content.state !== 'asked'
    case 'agent_message':
    case 'agent_thought':
    case 'notice':
    case 'step_result':
    case 'arrival':
    case 'pictures':
    case 'canvas':
    // An artifact's picture is read from the artifact, kept current; it never waits open.
    case 'artifact':
    // A small change's card and Auto's line are read from the task or kept current; neither waits open.
    case 'small_change':
    case 'model_move':
      return true
    // The merge line's card moves in place until every pull request on it has merged; a later ask is a card of its own.
    case 'merge_line':
      return item.content.rows.every((row) => row.state === 'merged')
  }
}

/** Streamed text the store now holds in full needs no streamed copy. */
export const caughtUp = (streaming: ReadonlyMap<string, Streamed>, items: ReadonlyArray<ThreadItem>): ReadonlyMap<string, Streamed> => {
  const kept = new Map(streaming)
  for (const item of items) {
    const live = kept.get(item.id)
    if (
      live !== undefined &&
      'text' in item.content &&
      typeof item.content.text === 'string' &&
      item.content.text.length >= live.text.length
    )
      kept.delete(item.id)
  }
  return kept.size === streaming.size ? streaming : kept
}

/** What the person said that still waits: a change to what they said moves it on, so these are read again. */
export const waiting = (items: ReadonlyArray<ThreadItem>): ReadonlyArray<string> =>
  items.flatMap((item) => (item.kind === 'user_message' && item.input?.state === 'queued' && !isSending(item.id) ? [item.id] : []))

/**
 * Whether what waits its turn shows in the composer's queue: behind a turn
 * running, or with no agent on the thread to take it, where it could wait
 * for long. The person's own send shows there from its first frame when the
 * runtime says it will wait (`accepting`), so a mid-turn message never shows
 * in the thread first. A message the runtime has claimed but not begun
 * reading yet is not shown as waiting: the agent is reading it now.
 */
export const queueShown = (
  session: { readonly turnRunning: boolean } | null,
  sending: boolean,
  accepting?: 'now' | 'queued',
  items: ReadonlyArray<ThreadItem> = [],
): boolean =>
  (sending && accepting === 'queued') ||
  session?.turnRunning === true ||
  (session === null &&
    (!sending ||
      items.some(
        (item) =>
          item.kind === 'user_message' &&
          item.input?.state === 'queued' &&
          item.input.held !== true &&
          !item.input.interrupting &&
          item.input.claimed !== true &&
          !locallyReading(item),
      )))

/**
 * Whether what waits after the agent's last reply is being read now, with
 * nothing to wait behind: no turn runs, and the person's own send is on its
 * way (which may start the agent), or the agent holds the thread, idle or
 * starting, with nothing keeping it from reading (`kept`, as a task waiting
 * for a place or for its agent's usage). What it reads is the reply the
 * person waits for, not a queue, while the agent starts as much as after.
 */
export const readingNow = (
  session: { readonly turnRunning: boolean; readonly held: boolean; readonly state: string } | null,
  sending: boolean,
  kept = false,
  accepting?: 'now' | 'queued',
): boolean =>
  !kept &&
  session?.turnRunning !== true &&
  (sending || session?.held === true || session?.state === 'starting' || (session === null && accepting === 'now'))

/**
 * What waits its turn, oldest first, in the composer where the person can
 * edit it or take it back, when the queue shows, with the images that went
 * with it. A message sent now isn't there: it goes first, as soon as the
 * turn stops.
 */
export const queuedOf = (
  items: ReadonlyArray<ThreadItem>,
  shown: boolean,
  readingLocally = false,
): ReadonlyArray<{
  readonly id: string
  readonly move?: string
  readonly text: string
  readonly attached?: string
  readonly pictures: ReadonlyArray<Picture>
  readonly files: ReadonlyArray<AttachedFile>
  readonly dictated?: boolean
  /** Its comments on lines of the diff, as they went (decisions: desktop-app § Comments on the diff). */
  readonly comments?: ReadonlyArray<LineComment>
}> =>
  !shown
    ? []
    : items.flatMap((item) =>
        item.kind === 'user_message' &&
        item.input?.state === 'queued' &&
        item.input.held !== true &&
        !item.input.interrupting &&
        item.input.claimed !== true &&
        !(readingLocally && locallyReading(item))
          ? [
              {
                id: item.id,
                move: messageMove(item),
                text: item.content.text,
                ...(item.content.pictures.length + item.content.files.length === 0
                  ? {}
                  : { attached: attachedText(item.content.pictures.length, item.content.files.length) }),
                pictures: item.content.pictures,
                files: item.content.files,
                ...(item.input.dictated === true ? { dictated: true } : {}),
                ...(item.content.comments === undefined || item.content.comments.length === 0
                  ? {}
                  : { comments: item.content.comments.map(({ id: _id, ...comment }) => comment) }),
              },
            ]
          : [],
      )

/** A message taken back, as the window holds it until the runtime's word of it arrives. */
export const takenBack = (items: ReadonlyArray<ThreadItem>, itemId: string): ReadonlyArray<ThreadItem> =>
  items.flatMap((item) =>
    item.id === itemId && item.kind === 'user_message' && item.input !== null
      ? [{ ...item, input: { ...item.input, state: 'withdrawn' as const } }]
      : [],
  )

/** A queued message back in the composer: in place of nothing, or after what is already written. */
export const withQueued = (draft: string, text: string): string => (draft.trim() === '' ? text : `${draft.trimEnd()}\n\n${text}`)

/**
 * Reads that can come back out of order, as the runtime answers each on its
 * own: an answer is kept only if no read of the same thing began after it,
 * so an earlier answer never puts back what a later one replaced. `landed`
 * waits for the newest read of a thing, whichever began last: the one kept.
 */
export const newestReads = (head?: string) => {
  const begun = new Map<string, { readonly read: number; readonly landed: Promise<void> }>()
  // A head waits for its associated item reads. Publish them in one notification batch, so new work never
  // appears with the previous session's idle state, nor a running session with its input still queued.
  let held: Array<() => void> | null = null
  let reads = 0
  const newest = <A>(key: string, read: Promise<A>, keep: (value: A) => void, fail: (failure: unknown) => void): Promise<void> => {
    reads += 1
    const mine = reads
    if (key === head) held ??= []
    const landed = read.then((value) => {
      const commit = () => {
        if (begun.get(key)?.read === mine) keep(value)
      }
      if (key !== head && held !== null) held.push(commit)
      else if (key === head && begun.get(key)?.read === mine)
        notifyManager.batch(() => {
          commit()
          // A rewritten conversation can start a whole new head read from keep; wait for that one instead.
          if (begun.get(key)?.read !== mine) return
          const ready = held
          held = null
          for (const item of ready ?? []) item()
        })
      else commit()
    }, fail)
    begun.set(key, { read: mine, landed })
    return landed
  }
  /**
   * One read of several things, as `newest` reads each: `keep` is given, at once, those of them no read began after,
   * so a burst read together is shown in one write.
   */
  const many = <A>(
    keys: ReadonlyArray<string>,
    read: Promise<ReadonlyMap<string, A>>,
    keep: (values: ReadonlyMap<string, A>) => void,
    fail: (failure: unknown) => void,
  ): Promise<void> => {
    reads += 1
    const mine = reads
    const landed = read.then((values) => {
      const commit = () => {
        const kept = new Map([...values].filter(([key]) => begun.get(key)?.read === mine))
        if (kept.size > 0) keep(kept)
      }
      if (held !== null) held.push(commit)
      else commit()
    }, fail)
    for (const key of keys) begun.set(key, { read: mine, landed })
    return landed
  }
  const landed = async (key: string) => {
    for (let now = begun.get(key); now !== undefined; now = begun.get(key)) {
      await now.landed
      if (begun.get(key) === now) return
    }
  }
  return Object.assign(newest, { many, landed })
}
