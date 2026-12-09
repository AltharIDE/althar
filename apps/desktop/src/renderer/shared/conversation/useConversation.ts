import { hashKey, type QueryKey, type UseQueryResult } from '@tanstack/react-query'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'

import {
  type ConversationView,
  type FieldAnswer,
  type SessionSummary,
  type ThreadItem,
  type WatchEvent,
  refusedAs,
} from '@althar/contracts'

import { messageOf } from '../../data/client'
import { type PressOrder, usePress } from '../../data/press'
import { useServices, useWatch } from '../../data/Services'
import type { OutputSoFar } from '../items/handed'
import type { Heard } from '../items/heard'
import {
  inView,
  isSending,
  mergeItems,
  newestReads,
  queueShown,
  releasedReadings,
  sending,
  takenBack,
  unsent,
  waiting,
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
 * It reads the thread's newest page once, then only what changes: an item
 * that changed is read alone, and anything else about the thread (the agent
 * working, what waits) reads its head again, without its items. Earlier
 * items are read a page at a time, when asked for. What the person says shows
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

/** What a screen hears on the change feed that is its own: handled, its head to read again, or the items it holds of a kind. */
export type Own = true | 'head' | ThreadItem['kind'] | undefined

/** A conversation as its screen has it: where its thread is kept and how it is read, and what differs between screens. */
export interface ConversationOf<S extends Talk> {
  /** Where the window keeps the thread (data/reads.ts), and the thread as read there. */
  readonly key: QueryKey
  readonly thread: UseQueryResult<S>
  /** Its thread's id, once known: a task's from the start, the coordinator's once it is read. */
  readonly threadId: string | null
  /** Its head, without its items. */
  readonly head: () => Promise<S>
  /** The page of its items before the one at `before`. */
  readonly page: (before: number) => Promise<S>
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
  /** Its head read again, with the items it may have moved on (`waiting`) and those asked. */
  readonly readHead: (also?: Iterable<string>) => Promise<void>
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

export const useConversation = <S extends Talk>(of: ConversationOf<S>): Conversation<S> => {
  const { client, cache } = useServices()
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
  const changed = useRef({ head: false, kinds: new Set<ThreadItem['kind']>(), items: new Set<string>() })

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

  // What a burst of changes touched (every card the thread holds, as the work it shows moves) is read in one call, and
  // shows in one write.
  const readItems = useCallback(
    (ids: Iterable<string>) => {
      const asked = [...ids]
      if (threadId === null || asked.length === 0) return Promise.resolve()
      const was = held()
      const version = was === undefined ? undefined : given.current.version(was)
      return newest.many(
        asked,
        client.getThreadItems(threadId, asked),
        // One the thread keeps for Althar alone, such as what its agent could see, is nothing to draw, and nothing wrong: it
        // goes, if the window held it.
        (read) =>
          setSnapshot((current) => {
            const kept = current.items.filter((one) => read.get(one.id) !== null)
            // Read before the thread was rewritten: what it found is of another thread, and only what went, goes.
            if (version !== undefined && given.current.version(current) !== version)
              return kept.length === current.items.length ? current : { ...current, items: kept }
            const shownIn = given.current.view?.(current)
            const found = [...read.values()].filter(
              (item): item is ThreadItem => item !== null && (shownIn === undefined || inView(shownIn, current.items, item)),
            )
            return { ...current, items: mergeItems(kept, found) }
          }),
        fail,
      )
    },
    [client, threadId, newest, held, fail, setSnapshot],
  )

  // What the agent was last picked to, until the thread says it: a pick made before the last one was taken goes from there.
  const lastPick = useRef<Choice | null>(null)
  /**
   * The thread's head again: the agent working, what waits. Its items stay as they are, but for those it may have moved
   * on, read after it and published with it: what still waits its turn, and what else is asked. The thread never shows new
   * work under an idle head, nor the turn running while what it took still waits in the queue.
   */
  const readHead = useCallback(
    (also: Iterable<string> = []) =>
      // Asked of a thread the screen no longer shows, as by a press made before it went to another: nothing to read.
      elsewhere()
        ? Promise.resolve()
        : newest(
            'head',
            given.current.head().finally(() => readItems(new Set([...also, ...waiting(held()?.items ?? NO_ITEMS)]))),
            (head) => {
              const { over, whole } = given.current
              const shown = over(head, cache.getQueryData<S>(key))
              if (shown === null) return
              if (shown === 'whole') {
                // Read whole as the thread it is: not where the screen has gone to another since this was begun.
                if (whole !== undefined && !elsewhere()) void newest('head', whole(), (fresh) => cache.setQueryData(key, fresh), fail)
                return
              }
              cache.setQueryData<S>(key, shown)
            },
            fail,
          ),
    [cache, key, newest, readItems, held, fail, elsewhere],
  )

  const asSeen = useCallback(
    async (draftId: string, send: () => Promise<unknown>) => {
      try {
        await send()
      } catch (failure) {
        if (refusedAs(failure, 'DraftChanged')) {
          const card = (held()?.items ?? NO_ITEMS).find(
            (item) => (item.kind === 'issue_draft' || item.kind === 'review_draft') && item.content.draftId === draftId,
          )
          if (card !== undefined) await readItems([card.id])
        }
        throw failure
      }
    },
    [held, readItems],
  )

  const releaseUnstarted = useCallback(
    (moves: ReadonlyArray<string>) =>
      setSnapshot((current) => {
        if (current.session !== null) return current
        return { ...current, items: releasedReadings(current.items, moves) }
      }),
    [setSnapshot],
  )
  useUnstartedSend(snapshot?.session == null, snapshot?.items ?? NO_ITEMS, readHead, releaseUnstarted)

  /** Reads what the gathered changes touched. */
  const readChanged = useCallback(() => {
    timer.current = undefined
    const { head, kinds, items } = changed.current
    changed.current = { head: false, kinds: new Set(), items: new Set() }
    if (threadId === null) return
    const read = new Set(items)
    // The cards it holds of a kind the screen heard moved, such as a task's as it moves in threads of its own.
    if (kinds.size > 0) for (const item of held()?.items ?? NO_ITEMS) if (kinds.has(item.kind)) read.add(item.id)
    void (head ? readHead(read) : readItems(read))
  }, [threadId, held, readHead, readItems])

  // Hidden while its screen is kept (`KeptScreens`) as well as gone, it hears nothing: the read it gathered for waits, and
  // its timer goes, or shown again it would gather what it hears for a read that never comes. Shown again, what it had
  // gathered is read, though nothing more of it is heard: the screen reads itself whole again only where it missed something.
  useEffect(() => {
    const { head, kinds, items } = changed.current
    if (head || kinds.size > 0 || items.size > 0) timer.current ??= setTimeout(readChanged, GATHER)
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
      // Settings'.
      if (
        event._tag === 'Output' ||
        event._tag === 'PlanUsage' ||
        event._tag === 'CloudAccount' ||
        event._tag === 'Drafting' ||
        event._tag === 'Streaming' ||
        event._tag === 'Terminals' ||
        event._tag === 'Launches' ||
        event._tag === 'Background'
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
      if (event.aggregateType === 'thread_item') changed.current.items.add(event.aggregateId)
      else changed.current.head = true
      // A message delivered changes its input, not its item: read again what still shows as queued.
      if (event.aggregateType === 'user_input') for (const id of waiting(held()?.items ?? NO_ITEMS)) changed.current.items.add(id)
    } else if (own === 'head') changed.current.head = true
    else changed.current.kinds.add(own)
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
      const first = snapshot?.items[0]
      if (first === undefined || !snapshot?.earlier) return Promise.resolve()
      setLoadingEarlier(true)
      const { version } = given.current
      const was = version(snapshot)
      const request = given.current
        .page(first.sequence)
        .then((page) => {
          // A page read before the thread was rewritten is of another thread, though the thread is the same.
          setSnapshot((current) =>
            current.threadId === page.threadId && version(current) === was && version(page) === was
              ? { ...current, items: mergeItems(current.items, page.items), earlier: page.earlier }
              : current,
          )
        })
        .catch((error) => {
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
    [threadId, snapshot, setSnapshot, fail],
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
    changeIssueDraft: (draftId, edit) => act(() => client.changeIssueDraft({ draftId, ...edit })),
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
