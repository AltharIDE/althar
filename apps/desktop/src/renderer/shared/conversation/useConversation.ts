import { hashKey, type QueryKey, type UseQueryResult } from '@tanstack/react-query'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'

import { type ConversationView, type FieldAnswer, type SessionSummary, type ThreadItem, type WatchEvent } from '@althar/contracts'

import type { Thread } from '@althar/client-store'

import { messageOf } from '../../data/client'
import { type PressOrder, usePress } from '../../data/press'
import { useServices, useWatch } from '../../data/Services'
import { caughtUp, useHeld } from '../../data/synced'
import type { OutputSoFar } from '../items/handed'
import type { Heard } from '../items/heard'
import {
  inView,
  isSending,
  mergeItems,
  newestReads,
  ofTheHead,
  queueShown,
  releasedReadings,
  sending,
  takenBack,
  unsent,
} from '../items/items'
import { type Choice, moveTo, runningOn, startOf, upcomingOn } from '../models/models'
import type { Streamed } from '../thread/thread'
import { type Outgoing, sentWith } from '../composer/useAttachments'
import { useOutputs } from '../items/useOutputs'
import { useStreamed } from '../items/useStreamed'
import { useUnstartedSend } from '../composer/useUnstartedSend'

/*
 * A conversation's view model, the one every thread with a composer stands
 * on: a task's (and so an aside's, and an artifact's chat), and a project's
 * coordinator's. Each screen keeps what is its own around it: a task its
 * steps, outputs and Ship, the coordinator its plans and cleared view.
 *
 * Its items are the window's store's (data/synced.ts), held while it shows,
 * current with the workspace as each change arrives with the items it moved, and
 * earlier ones read a page at a time into the store, when asked for; anything
 * else about the thread (the agent working, what waits) reads its head again,
 * without its items. What the person says shows
 * at once, as the window's copy until the store's arrives; what they take
 * back from the queue leaves it at once; and each press shows what it changes
 * from the press (data/press.ts), held over what is read until a head read
 * after its answer is shown, so a read from before it never takes it back.
 */

/** How long changes are gathered before they are read. */
const GATHER = 25

/** What the person sends, or hands over with: the one press `pending` is of. */
const SEND = 'send'

/** Any other: under way by this key, which nothing shows. */
const PRESS = 'act'

/** A thread not yet read has no items. */
const NO_ITEMS: ReadonlyArray<ThreadItem> = []

/** What every conversation's thread has, a task's and the coordinator's alike. */
export interface Talk {
  readonly threadId: string
  /** Where the workspace's order stood as it was read: the store's items show with it once the store stands as far on. */
  readonly cursor: number
  /** The runtime's placement for a new message. */
  readonly accepting?: 'now' | 'queued' | undefined
  readonly session: SessionSummary | null
  readonly items: ReadonlyArray<ThreadItem>
  readonly earlier: boolean
}

/**
 * What a press shows of the thread before the runtime says so, and the setting it changes: held over the thread as read,
 * by its press, until a head read after its answer is shown. Once a press is confirmed, an earlier one of the same setting
 * still waiting shows no more, as the later is what the person wants. Without a setting, it stands alone.
 */
export interface Showing<S> {
  readonly setting?: string
  readonly show: (snapshot: S) => S
}

/** What a screen hears on the change feed that is its own: handled, or its head to read again. */
export type Own = true | 'head' | undefined

/** A conversation as its screen has it: where its thread is kept and how it is read, and what differs between screens. */
export interface ConversationOf<S extends Talk> {
  /** Where the window keeps the thread (data/reads.ts), and the thread as read there. */
  readonly key: QueryKey
  readonly thread: UseQueryResult<S>
  /** Its thread's id, once known: a task's from the start, the coordinator's once it is read. */
  readonly threadId: string | null
  /** Its head, without its items. */
  readonly head: () => Promise<S>
  /**
   * The page of its items before the one at `before`, where the screen reads its earlier items itself, as the coordinator
   * does its view's where it is cut at a mark; without it, or with the view whole, they are read into the store.
   */
  readonly page?: (before: number) => Promise<S>
  /** Moves on as the thread is rewritten, by an undo or a cleared view: a page or an item read before it is of another thread. */
  readonly version: (snapshot: S) => number | undefined
  /** The coordinator's view of its thread, cleared or whole: an item read alone, or streamed, from before a clear isn't in it. */
  readonly view?: (snapshot: S) => ConversationView
  /**
   * A head read over what is held: what shows. `whole` where the thread is read whole again instead (with `whole`), as a
   * task's is once an undo rewrote it; null where the head is of the thread before a rewrite, and goes.
   */
  readonly over: (head: S, held: S | undefined) => S | 'whole' | null
  /** The thread read whole, where a head says it was rewritten (`over`). */
  readonly whole?: () => Promise<S>
  /** What only a head read changes of what is held: a press is under way until it isn't what it was as the press was answered. */
  readonly headOf: (snapshot: S) => unknown
  /**
   * What the screen hears on the change feed of its own, before the thread's own changes, with the thread as the window
   * holds it and the way to change it there.
   */
  readonly hear?: (event: WatchEvent, held: S | undefined, setSnapshot: (change: (current: S) => S) => void) => Own
  /**
   * A model picked with no lead on the thread starts one on it, as a task's does; or waits for what the person says next,
   * as the coordinator's does.
   */
  readonly pickStarts: boolean
  /** Each failure, as the line over the composer says it: what more of it the screen keeps. */
  readonly noted?: (failure: unknown) => void
}

/** What a screen's own presses and reads are made of: the conversation's, so they show, wait and fail as its own do. */
export interface ConversationTools<S extends Talk> {
  /** Changes the thread as the window keeps it; nothing before it is first read. */
  readonly setSnapshot: (change: (current: S) => S) => void
  /** Its head read again. */
  readonly readHead: () => Promise<void>
  /** Reads that come back out of order, the newest kept (`newestReads`), the head's among them. */
  readonly newest: ReturnType<typeof newestReads>
  /** Marks a press under way, or no longer, by its key. */
  readonly mark: (which: string, by: 1 | -1) => void
  readonly setError: (error: string | null) => void
  /** Says what went wrong, over the composer. */
  readonly fail: (failure: unknown) => void
  /**
   * The order the screen's presses are made in, its own and the conversation's alike (`usePress`'s `order`), giving each
   * its place: what each shows is held by it, so no press of the screen's takes back, or supersedes, what another shows.
   */
  readonly order: PressOrder
  /** What the presses under way show, by their place in `order` (`Showing`). */
  readonly setShows: (change: (now: ReadonlyMap<number, Showing<S>>) => ReadonlyMap<number, Showing<S>>) => void
  /**
   * A press answered: under way by its key, and what it shows held, until a head read begun after its answer is shown;
   * kept (`setting`), it supersedes every earlier press of its setting still waiting.
   */
  readonly confirm: (which: string, press: number, setting?: string) => Promise<void>
  /**
   * What the person says, shown at once as the window's copy until the store's arrives, and gone again if Althar doesn't
   * take it. Whether Althar has it: once the action says so (`accepted`), or once it succeeds, so what fails after, such as
   * starting the agent that reads it, is said, but the message stays where it is and is never sent twice.
   */
  readonly shown: (
    text: string,
    disposition: 'after_current' | 'interrupt_and_continue',
    action: (accepted: (reading?: boolean) => void) => Promise<unknown>,
    images: Outgoing | undefined,
    queued?: boolean,
  ) => Promise<boolean>
  /**
   * Sends a draft as the person saw it, by its card's revision (Post, File). Refused as changed since (`DraftChanged`), as a
   * socket or its drafter changed it, its card is read again, so it shows the draft as it is now for them to press again.
   */
  readonly asSeen: (draftId: string, send: () => Promise<unknown>) => Promise<void>
}

export interface Conversation<S extends Talk> {
  /** The thread's head and the items read so far, oldest first, with what the presses under way show over it. */
  readonly snapshot: S | null
  /** Text still streaming, by thread item: held apart, for what shows it to read (`useStreaming`). */
  readonly streaming: Heard<Streamed>
  /** Commands' output as far as it has come, by their tool call's item, while they run: held apart (`usePrinted`). */
  readonly outputs: Heard<OutputSoFar>
  readonly error: string | null
  /** What the person said is on its way, or the agent it starts: until the thread's head is read again after it. */
  readonly pending: boolean
  /** The presses under way, by key. */
  readonly busy: ReadonlySet<string>
  /** Earlier items are on their way. */
  readonly loadingEarlier: boolean
  /** Rejects on failure; quiet keeps automatic reads from opening the global error notice. */
  readonly loadEarlier: (quiet?: boolean) => Promise<void>
  /** Says something now, interrupting the agent: after what it is doing, it reads this first. */
  readonly sendNow: (body: string, images?: Outgoing) => Promise<boolean>
  /**
   * Takes back a message still waiting its turn: out of the queue at once, false for one still on its way. Where the agent
   * already had it, it comes back as it was, the line says why, and `refused` is called, to put back what it was taken for.
   */
  readonly takeBack: (itemId: string, refused?: () => void) => boolean
  /**
   * Sends a message waiting its turn now, interrupting the agent: out of the queue, and said again, at once. Where the agent
   * already had it, it stays as it was, said why; where Althar didn't take it, `unsent` puts it back to send again.
   */
  readonly sendQueuedNow: (itemId: string, body: string, images?: Outgoing, unsent?: () => void) => void
  /** Hands the conversation to another agent with what the person says, and any images: its first turn, after its brief. */
  readonly handOver: (choice: Choice, body: string, images?: Outgoing) => Promise<boolean>
  /** Tries the agent's last turn again, where it failed: what the person said in it goes again. */
  readonly tryAgain: () => Promise<void>
  /** Has the agent compact its context, after what it was told before. */
  readonly compact: () => Promise<void>
  /** Puts the agent on the model and effort chosen; whether it was taken, for the picker to go back to what it was if not. */
  readonly choose: (choice: Choice) => Promise<boolean>
  /** Answers the agent's question: what went wrong, in words, or null when it went through. */
  readonly answerQuestion: (attentionId: string, answers: Readonly<Record<string, FieldAnswer>>) => Promise<string | null>
  /**
   * Files an issue the agent drafted, as the person says, as its card showed it (`revision`); `atOnce`, Always file at once,
   * says to the agent, only once this one went, that the rest are filed at once. Changes it before; or throws it away.
   * Filing and throwing away resolve to whether the runtime took it; refused, the conversation says why.
   */
  readonly fileIssueDraft: (draftId: string, revision?: number, atOnce?: boolean) => Promise<boolean>
  readonly changeIssueDraft: (
    draftId: string,
    edit: { readonly title: string; readonly body: string; readonly labels: ReadonlyArray<string> },
    /** Called where it didn't go through, for the form to stay on what the person wrote. */
    refused?: () => void,
  ) => Promise<void>
  readonly discardIssueDraft: (draftId: string) => Promise<boolean>
  /** Applies changes to an issue the agent or Althar proposed, or throws them away. */
  readonly applyIssueChanges: (changesId: string) => Promise<void>
  readonly discardIssueChanges: (changesId: string) => Promise<void>
  /** From an issue card: issues filed and changed at once from now on, or each on a card first, said to the agent. */
  readonly preferIssueCards: (atOnce: boolean) => Promise<void>
  /** Stops a run whose card is in the thread, or clears one that ended from it. */
  readonly stopLaunch: (id: string) => Promise<void>
  readonly clearLaunch: (id: string) => Promise<void>
  readonly dismissError: () => void
  readonly tools: ConversationTools<S>
}

/**
 * The thread's items as the store holds them, over the thread as the window keeps it: each as the store has it now, the
 * store's copy of a message in place of the window's (`mergeItems`), what the store no longer has gone, and the window's
 * copies of what is on its way kept. Held at another version of the conversation, the store's are of another thread: the
 * window's stay until the store reads this one.
 *
 * The coordinator's view, cut at its mark, is read a page at a time of its own, with what is still open carried in, while
 * the store holds the thread's newest: it shows only what is in the view of the store's, keeps what it read from before
 * the part the store holds, as current as the store has each, and has earlier items where its own reads say so. Whole,
 * its view is the thread as the store holds it.
 */
const withStored = <S extends Talk>(current: S, stored: Thread, version: number | undefined, given: ConversationView | undefined): S => {
  if (stored.version !== null && version !== undefined && stored.version !== version) return current
  // A whole view is the thread's, as the store holds it.
  const view = given?.from === null ? undefined : given
  const shown = view === undefined ? stored.items : stored.items.filter((item) => inView(view, current.items, item))
  const there = new Set(shown.map((item) => item.id))
  // Where the part the store holds begins: before it, the store says nothing of what is gone.
  const from = view === undefined || stored.held.whole ? -Infinity : (stored.items[0]?.sequence ?? Infinity)
  const items = mergeItems(current.items, shown).flatMap((item) => {
    // The head's own, as a small change's card, are the head's to keep current: the store never has them.
    if (there.has(item.id) || isSending(item.id) || ofTheHead(item)) return [item]
    if (item.sequence >= from) return []
    return [stored.byId.get(item.id)?.item ?? item]
  })
  const earlier = view === undefined ? !stored.held.whole : current.earlier
  return items.length === current.items.length && items.every((item, at) => item === current.items[at]) && earlier === current.earlier
    ? current
    : { ...current, items, earlier }
}

export const useConversation = <S extends Talk>(of: ConversationOf<S>): Conversation<S> => {
  const { client, cache, synced } = useServices()
  const { threadId, thread } = of
  // What the screen gives, as of its last render: read by what runs later, never in render.
  const given = useRef(of)
  useLayoutEffect(() => {
    given.current = of
  })
  // Where the window keeps the thread, the same for as long as it names the same place: what is begun for one thread lands
  // on that one.
  const hash = hashKey(of.key)
  const [place, setPlace] = useState(() => ({ hash, key: of.key }))
  if (place.hash !== hash) setPlace({ hash, key: of.key })
  const { key } = place
  // What the presses under way show of it, each held over the thread as read until a read after its answer is shown.
  const [shows, setShows] = useState<ReadonlyMap<number, Showing<S>>>(new Map())
  // The messages taken back from the queue, out of it at once, until a read of each says so.
  const [withdrawn, setWithdrawn] = useState<ReadonlySet<string>>(new Set())
  const readNow = thread.data ?? null
  if (readNow !== null && withdrawn.size > 0) {
    const still = [...withdrawn].filter((id) =>
      readNow.items.some((item) => item.id === id && item.kind === 'user_message' && item.input?.state === 'queued'),
    )
    if (still.length !== withdrawn.size) setWithdrawn(new Set(still))
  }
  const snapshot = useMemo(() => {
    if (readNow === null || (shows.size === 0 && withdrawn.size === 0)) return readNow
    const taken =
      withdrawn.size === 0
        ? readNow
        : { ...readNow, items: readNow.items.flatMap((item) => (withdrawn.has(item.id) ? takenBack([item], item.id) : [item])) }
    return [...shows.values()].reduce((now, change) => change.show(now), taken)
  }, [readNow, shows, withdrawn])
  const view = snapshot === null ? undefined : of.view?.(snapshot)
  // What its agent is still saying, while the window hears it.
  const streaming = useStreamed(threadId, snapshot?.items ?? NO_ITEMS, view, snapshot === null ? undefined : of.version(snapshot))
  // What its commands have printed so far, while they run.
  const outputs = useOutputs(threadId, snapshot?.items ?? NO_ITEMS, snapshot?.session?.turnRunning ?? false)
  const [failed, setError] = useState<string | null>(null)
  const error = failed ?? (thread.error === null ? null : messageOf(thread.error))
  // What is on its way to the runtime, by each press's key, so a press marks only its own control busy: how many of each.
  const [under, setUnder] = useState<ReadonlyMap<string, number>>(new Map())
  const busy = useMemo<ReadonlySet<string>>(() => new Set(under.keys()), [under])
  // Its presses, each its own, in the one order the screen's are made in: what fails is taken back whichever it was, an
  // older one too.
  const made = useRef(0)
  const order = useCallback(() => ++made.current, [])
  const pressed = usePress({ order })
  const [loadingEarlier, setLoadingEarlier] = useState(false)
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const [newest] = useState(() => newestReads('head'))
  // The changes gathered for a read of the head, and the thread whose items wait for it since the first was heard.
  const changed = useRef<{ head: boolean; holds: string | null }>({ head: false, holds: null })

  /** The thread as the window holds it now, for what lands later. */
  const held = useCallback(() => cache.getQueryData<S>(key), [cache, key])

  /** The screen shows another thread now than the one this was made for: what is read of the screen's is not this one's. */
  const elsewhere = useCallback(() => hashKey(given.current.key) !== hashKey(key), [key])

  const setSnapshot = useCallback(
    (change: (current: S) => S) => cache.setQueryData<S>(key, (current) => (current === undefined ? current : change(current))),
    [cache, key],
  )

  const fail = useCallback((failure: unknown) => {
    setError(messageOf(failure))
    given.current.noted?.(failure)
  }, [])

  // Its items, held in the store while it shows, and put over the thread as the window keeps it as the store moves.
  useHeld(synced, threadId === null ? null : { of: 'items', threadId })
  // How many reads of each thread's head its items wait for, gathered or under way: what the store has of it meanwhile
  // shows with the head, not under the one before.
  const awaited = useRef(new Map<string, number>())
  const waiting = useCallback((thread: string | null) => thread !== null && (awaited.current.get(thread) ?? 0) > 0, [])
  const awaits = useCallback((thread: string, by: 1 | -1) => {
    const count = (awaited.current.get(thread) ?? 0) + by
    if (count > 0) awaited.current.set(thread, count)
    else awaited.current.delete(thread)
  }, [])
  // What waits on the store for this thread, given up as the screen goes to another or goes: it would wait for nothing.
  const leaving = useRef(new AbortController())
  useEffect(() => {
    const controller = new AbortController()
    leaving.current = controller
    return () => controller.abort()
  }, [threadId])

  /** A thread as read, with the store's items over it where the store has read them. */
  const withItems = useCallback(
    (current: S): S => {
      const now = synced.screens.thread(threadId ?? '').getSnapshot()
      return now.held.read ? withStored(current, now, given.current.version(current), given.current.view?.(current)) : current
    },
    [synced, threadId],
  )

  /** Puts the store's items over the thread as the window keeps it, written only where they moved it. */
  const showItems = useCallback(() => {
    const current = held()
    if (current === undefined || elsewhere()) return
    // A write of the same thread draws every screen that reads it again all the same.
    const next = withItems(current)
    if (next !== current) cache.setQueryData<S>(key, next)
  }, [held, elsewhere, withItems, cache, key])

  // Heard of the store, not drawn from it: the screen draws once, as the window's copy is written, and not at all where
  // the store only marked them stale or read them again as they were.
  useLayoutEffect(() => {
    if (!waiting(threadId)) showItems()
    return synced.screens.thread(threadId ?? '').subscribe(() => {
      if (!waiting(threadId)) showItems()
    })
  }, [synced, threadId, showItems, waiting])
  // And as a read of the thread lands with the items it read: the store may have read them on since, and move no more to
  // say so. Not as the window marks its copy itself, as a message its lead never took goes back in the queue: that copy
  // has the store's items already, and the mark over them. Written only where the store's move it, so once.
  const fetching = thread.isFetching
  useLayoutEffect(() => {
    if (!fetching && !waiting(threadId)) showItems()
  }, [fetching, threadId, showItems, waiting])

  // What the agent was last picked to, until the thread says it: a pick made before the last one was taken goes from there.
  const lastPick = useRef<Choice | null>(null)
  /**
   * The thread's head again: the agent working, what waits. Its items are the store's, which stay as they are, and where
   * the screen shows some it shows once the store has them as current as what moved it, as far on in the workspace's order as
   * the head was read: the thread never shows new work under an idle head, nor the turn running while what it took still
   * waits in the queue. One with none to show yet shows at once. `gathered`, the thread whose items have waited for it
   * since its change was heard (`useWatch`), waits no more once it is shown.
   */
  const readHeadAfter = useCallback(
    (gathered: string | null) => {
      // Asked of a thread the screen no longer shows, as by a press made before it went to another: nothing to read.
      if (elsewhere()) {
        if (gathered !== null) awaits(gathered, -1)
        return Promise.resolve()
      }
      const waits = threadId !== null && (held()?.items.length ?? 0) > 0 ? threadId : null
      if (waits !== null) awaits(waits, 1)
      const { signal } = leaving.current
      return newest(
        'head',
        given.current.head().then(async (head) => {
          if (waits !== null) await caughtUp(synced, synced.screens.thread(waits), { cursor: head.cursor, signal })
          return head
        }),
        (head) => {
          const { over, whole } = given.current
          const shown = over(head, cache.getQueryData<S>(key))
          if (shown === null) return
          if (shown === 'whole') {
            // Read whole as the thread it is: not where the screen has gone to another since this was begun.
            if (whole !== undefined && !elsewhere())
              void newest('head', whole(), (fresh) => cache.setQueryData(key, withItems(fresh)), fail)
            return
          }
          // The head and the items the store read for it, in one write.
          cache.setQueryData<S>(key, withItems(shown))
        },
        fail,
      ).finally(() => {
        if (waits !== null) awaits(waits, -1)
        if (gathered !== null) awaits(gathered, -1)
        // What the store read while this waited, where it went another way than the head: failed, or another read after it.
        if (!waiting(threadId)) showItems()
      })
    },
    [cache, key, newest, fail, elsewhere, synced, threadId, held, withItems, showItems, awaits, waiting],
  )
  const readHead = useCallback(() => readHeadAfter(null), [readHeadAfter])

  /** Sends a draft as the person saw it; changed since, the store has its card as it is now, or will as its change arrives. */
  const asSeen = useCallback(async (_draftId: string, send: () => Promise<unknown>) => {
    await send()
  }, [])

  const releaseUnstarted = useCallback(
    (moves: ReadonlyArray<string>) =>
      setSnapshot((current) => {
        if (current.session !== null) return current
        return { ...current, items: releasedReadings(current.items, moves) }
      }),
    [setSnapshot],
  )
  useUnstartedSend(snapshot?.session == null, snapshot?.items ?? NO_ITEMS, readHead, releaseUnstarted)

  /** Reads its head again, once for the changes gathered. */
  const readChanged = useCallback(() => {
    timer.current = undefined
    const { head, holds } = changed.current
    changed.current = { head: false, holds: null }
    if (threadId !== null && head) return void readHeadAfter(holds)
    if (holds !== null) awaits(holds, -1)
  }, [threadId, readHeadAfter, awaits])

  // Hidden while its screen is kept (`KeptScreens`) as well as gone, it hears nothing: the read it gathered for waits, and
  // its timer goes, or shown again it would gather what it hears for a read that never comes. Shown again, what it had
  // gathered is read, though nothing more of it is heard: the screen reads itself whole again only where it missed something.
  useEffect(() => {
    if (changed.current.head) timer.current ??= setTimeout(readChanged, GATHER)
    return () => {
      clearTimeout(timer.current)
      timer.current = undefined
    }
  }, [readChanged])

  useWatch((event) => {
    const own = given.current.hear?.(event, held(), setSnapshot)
    if (own === true) return
    if (own === undefined) {
      // A command's output as far as it has come is useOutputs'; plan usage is the plan gauge's and the pickers'; what the
      // coordinator drafts is useDrafts'; what its agent is still saying is useStreamed's; the terminals are the status
      // line's; what Althar and an agent leave running is the screen's to hear, where it shows it; the Althar account is
      // Settings'; a log read again is the feed's, which reads the threads it moves whole again; who else is looking, no
      // conversation's.
      if (
        event._tag === 'SnapshotRequired' ||
        event._tag === 'Presence' ||
        event._tag === 'Output' ||
        event._tag === 'PlanUsage' ||
        event._tag === 'CloudAccount' ||
        event._tag === 'Drafting' ||
        event._tag === 'Streaming' ||
        event._tag === 'Terminals' ||
        event._tag === 'Launches' ||
        event._tag === 'Background' ||
        // What its agent has for the composer's `/` is usePicks'.
        event._tag === 'Commands'
      )
        return
      if (event.threadId !== threadId) return
      // How full its agent's context is, as it says: kept on its session, which the composer shows.
      if (event._tag === 'Context')
        return void setSnapshot((current) =>
          current.session === null
            ? current
            : { ...current, session: { ...current.session, context: { used: event.used, size: event.size } } },
        )
      // An item is the store's, which has it as it arrives; anything else of the thread may move its head too, a message
      // delivered or a turn begun, whose items the store has as well.
      if (event.aggregateType === 'thread_item') return
    }
    // Its items wait from now for the head this moved, which the store may hear the items of before it is read.
    changed.current.head = true
    if (changed.current.holds === null && threadId !== null && (held()?.items.length ?? 0) > 0) {
      changed.current.holds = threadId
      awaits(threadId, 1)
    }
    timer.current ??= setTimeout(readChanged, GATHER)
  })

  const earlierRequest = useRef<{ id: string | null; promise: Promise<void> } | null>(null)
  const loadEarlier = useCallback(
    (quiet = false) => {
      if (earlierRequest.current?.id === threadId && earlierRequest.current) {
        const pending = earlierRequest.current.promise
        return quiet
          ? pending
          : pending.catch((error) => {
              fail(error)
              throw error
            })
      }
      if (threadId === null || !snapshot?.earlier) return Promise.resolve()
      const { page, version, view } = given.current
      const was = version(snapshot)
      const before = snapshot.items[0]?.sequence
      // Read into the store, which lets go of a page read before the thread was rewritten: it is of another thread. Read by
      // the screen, from before its oldest item, where its view is cut at a mark, it is let go of here.
      const read =
        page === undefined || (view?.(snapshot).from ?? null) === null
          ? synced.older({ of: 'items', threadId })
          : before === undefined
            ? null
            : page(before).then((older) => {
                setSnapshot((current) =>
                  current.threadId === older.threadId && version(current) === was && version(older) === was
                    ? { ...current, items: mergeItems(current.items, older.items), earlier: older.earlier }
                    : current,
                )
              })
      if (read === null) return Promise.resolve()
      setLoadingEarlier(true)
      const request = read
        .catch((error: unknown) => {
          if (!quiet) fail(error)
          throw error
        })
        .finally(() => {
          if (earlierRequest.current?.promise !== request) return
          earlierRequest.current = null
          setLoadingEarlier(false)
        })
      earlierRequest.current = { id: threadId, promise: request }
      return request
    },
    [threadId, snapshot, synced, setSnapshot, fail],
  )

  const mark = useCallback(
    (which: string, by: 1 | -1) =>
      setUnder((now) => {
        const next = new Map(now)
        const count = (next.get(which) ?? 0) + by
        if (count > 0) next.set(which, count)
        else next.delete(which)
        return next
      }),
    [],
  )

  /**
   * Once the thread's head, as the window holds it, is no longer `was`: a head read begun since is shown, the one asked
   * for or one the runtime's word of the change began after it. Or once no read of the head is under way, where none could
   * be shown, as one that failed.
   */
  const shownSince = useCallback(
    (was: unknown) =>
      new Promise<void>((resolve) => {
        const now = () => {
          const kept = held()
          return kept === undefined ? undefined : given.current.headOf(kept)
        }
        if (now() !== was) return resolve()
        const stop = cache.getQueryCache().subscribe(() => {
          if (now() === was) return
          stop()
          resolve()
        })
        void newest.landed('head').then(() => {
          stop()
          resolve()
        })
      }),
    [cache, held, newest],
  )

  const confirm = useCallback(
    async (which: string, press: number, setting?: string) => {
      // What it shows holds until the thread is read again from here: the runtime's word from then on.
      const kept = held()
      const was = kept === undefined ? undefined : given.current.headOf(kept)
      void readHead()
      await shownSince(was)
      // Confirmed, it supersedes every earlier press of its setting still waiting: those show no more, whenever they answer.
      setShows((now) => {
        const left = [...now].filter(([one, it]) => one !== press && (setting === undefined || one > press || it.setting !== setting))
        return left.length === now.size ? now : new Map(left)
      })
      mark(which, -1)
    },
    [held, readHead, shownSince, mark],
  )

  /**
   * Runs an action as a press (data/press.ts), says what went wrong if it did, and reads the thread's head again: under
   * way by its own key (`which`), so nothing else shows as busy for it, until a head read begun after its answer is shown.
   * A press that shows something of the screen's own, as a task's interrupt pauses its goal, is the screen's, written
   * where it is, with what it shows (`setShows`). `acted` resolves to whether it went: refused, it is said and nothing throws.
   */
  const acted = useCallback(
    async (action: () => Promise<unknown>, which: string = PRESS): Promise<boolean> => {
      let press = 0
      const went = await pressed({
        show: (at) => {
          setError(null)
          mark(which, 1)
          press = at
        },
        send: action,
        back: (failure) => fail(failure),
      })
      await confirm(which, press)
      return went
    },
    [pressed, mark, fail, confirm],
  )
  const act = useCallback(
    async (action: () => Promise<unknown>, which?: string): Promise<void> => {
      await acted(action, which)
    },
    [acted],
  )

  const shown = (
    text: string,
    disposition: 'after_current' | 'interrupt_and_continue',
    action: (accepted: (reading?: boolean) => void) => Promise<unknown>,
    images: Outgoing | undefined,
    // Behind a turn running it waits its turn; handed to another agent, it is that one's first.
    queued = disposition === 'interrupt_and_continue' || queueShown(snapshot?.session ?? null, true, snapshot?.accepting),
  ) => {
    let id = ''
    setSnapshot((current) => {
      const next = sending(current.items, {
        text,
        queued,
        interrupting: disposition === 'interrupt_and_continue',
        ...(images?.dictated === true ? { dictated: true } : {}),
        ...(images === undefined ? {} : { pictures: images.pictures, files: images.attached }),
        ...(images?.comments === undefined ? {} : { comments: images.comments }),
      })
      id = next.id
      return { ...current, items: next.items }
    })
    let accepted = false
    const accept = (reading = true) => {
      if (!accepted) {
        accepted = true
        images?.onAccepted?.()
      }
      if (!reading) {
        setSnapshot((current) => ({ ...current, items: releasedReadings(current.items, [`message:${id}`]) }))
      }
    }
    return act(async () => {
      try {
        await action(accept)
        accept()
      } catch (failure) {
        if (!accepted) setSnapshot((current) => ({ ...current, items: unsent(current.items, id, text) }))
        else {
          setSnapshot((current) => ({ ...current, items: releasedReadings(current.items, [`message:${id}`]) }))
        }
        throw failure
      }
    }, SEND).then(() => accepted)
  }

  /** Out of the queue at once, held so until a read of it says so; back as it was where the agent already had it. */
  const withdraw = (itemId: string) => setWithdrawn((now) => new Set([...now, itemId]))
  const restore = (itemId: string) =>
    setWithdrawn((now) => {
      const next = new Set(now)
      next.delete(itemId)
      return next
    })

  return {
    snapshot,
    streaming,
    outputs,
    error,
    pending: under.has(SEND),
    busy,
    loadingEarlier,
    loadEarlier,
    sendNow: (body, images) =>
      shown(
        body,
        'interrupt_and_continue',
        async () =>
          threadId === null ? undefined : client.send({ threadId, body, disposition: 'interrupt_and_continue', ...sentWith(images) }),
        images,
      ),
    takeBack: (itemId, refused) => {
      // What is still on its way has nothing to take back yet.
      if (isSending(itemId)) return false
      setError(null)
      // Out of the queue from the press until a read of it says so, whatever lands before: the runtime's word of it reads it.
      withdraw(itemId)
      client.takeBack({ itemId }).catch((failure: unknown) => {
        restore(itemId)
        fail(failure)
        refused?.()
      })
      return true
    },
    sendQueuedNow: (itemId, body, images, unsent) => {
      if (isSending(itemId) || threadId === null) return
      setError(null)
      withdraw(itemId)
      // Taken back first, so one the agent already read is never said twice: the copy shown goes, and it stays where it was.
      let taken = false
      void shown(
        body,
        'interrupt_and_continue',
        async () => {
          try {
            await client.takeBack({ itemId })
          } catch (failure) {
            restore(itemId)
            throw failure
          }
          taken = true
          await client.send({ threadId, body, disposition: 'interrupt_and_continue', ...sentWith(images) })
        },
        images,
      ).then((sent) => {
        if (!sent && taken) unsent?.()
      })
    },
    handOver: (choice, body, images) =>
      shown(
        body,
        'after_current',
        async () => (threadId === null ? undefined : client.switchAgent({ ...startOf(threadId, choice), body, ...sentWith(images) })),
        images,
        false,
      ),
    // On its way as a send is: what it sends again shows as going at once, not as not sent.
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    tryAgain: () => act(async () => (threadId === null ? undefined : client.tryAgain({ threadId })), SEND),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    compact: () => act(async () => (threadId === null ? undefined : client.compactContext({ threadId }))),
    // oxlint-disable-next-line althar/press-at-once -- The picker shows the pick from the press, held until this answers whether it was taken.
    choose: async (choice) => {
      setError(null)
      let taken = true
      try {
        // As the cache has it now, not as this render had it: a head read may have landed since.
        const session = (held() ?? snapshot)?.session
        // While the agent holds the thread, or another session takes it over after the one going out let it go, the choice
        // changes the lead it has: from what it was last picked to, else what the runtime holds for its next turn, else what
        // it is on, so a pick back to what it is on cancels the one before. One the runtime no longer holds can't be moved:
        // the choice starts it, or waits for what the person says next (`pickStarts`).
        if (threadId !== null && session != null && (session.held || session.handover === true)) {
          const from = lastPick.current ?? upcomingOn(session) ?? runningOn(session)
          // With it, or going to it with a switch asked for a moment ago: the same agent again keeps its session.
          const holding = lastPick.current ?? runningOn(session)
          lastPick.current = choice
          await moveTo(client, threadId, from, choice, holding)
        } else if (threadId !== null && given.current.pickStarts) await client.startSession(startOf(threadId, choice))
      } catch (failure) {
        // Said where the thread says what went wrong; the picker goes back to what it was.
        fail(failure)
        taken = false
      }
      // The runtime has it as who leads next, or the lead as it was: read now, so the picker is told by the thread, not by
      // the window. The pick stands as the last until that read has landed: one made before it goes from here, not from the
      // thread as it was.
      try {
        await readHead()
        await newest.landed('head')
      } finally {
        if (lastPick.current === choice) lastPick.current = null
      }
      return taken
    },
    // What the person does with the cards the agent leaves in its thread.
    answerQuestion: (attentionId, answers) =>
      client.answerQuestion({ attentionId, answers }).then(
        () => null,
        (failure: unknown) => messageOf(failure),
      ),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    fileIssueDraft: (draftId, revision, atOnce) =>
      acted(async () => {
        await asSeen(draftId, () => client.fileIssueDraft({ draftId, ...(revision === undefined ? {} : { revision }) }))
        if (atOnce === true && threadId !== null) await client.preferIssueCards({ threadId, atOnce: true })
      }),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    changeIssueDraft: (draftId, edit, refused) =>
      act(() =>
        client.changeIssueDraft({ draftId, ...edit }).catch((failure: unknown) => {
          refused?.()
          throw failure
        }),
      ),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    discardIssueDraft: (draftId) => acted(() => client.discardIssueDraft({ draftId })),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    applyIssueChanges: (changesId) => act(() => client.applyIssueChanges({ changesId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    discardIssueChanges: (changesId) => act(() => client.discardIssueChanges({ changesId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    preferIssueCards: (atOnce) => act(async () => (threadId === null ? undefined : client.preferIssueCards({ threadId, atOnce }))),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopLaunch: (id) => act(() => client.stopLaunch({ id })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    clearLaunch: (id) => act(() => client.clearLaunch({ id })),
    dismissError: () => setError(null),
    tools: { setSnapshot, readHead, newest, mark, setError, fail, order, setShows, confirm, shown, asSeen },
  }
}
