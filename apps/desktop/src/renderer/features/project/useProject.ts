import { useQuery } from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import {
  ApiError,
  type AgentStatus,
  type CoordinatorSnapshot,
  type Draft,
  PAGE,
  type PlanStep,
  type ProjectList,
  type ProjectWorker,
  type ProjectRepository,
  type ProjectSummary,
  type TaskEnd,
  type ThreadItem,
  type FieldAnswer,
  type WorksIn,
} from '@althar/contracts'

import { messageOf, type RunRef } from '../../data/client'
import { AUTOMATIONS, CARDS } from '../../data/feed'
import { keys, reads } from '../../data/reads'
import { useServices, useWatch } from '../../data/services'
import { type ProjectWorkers, useProjectWorkersRead } from '../../shared/useProjectWorkers'
import type { OutputSoFar } from '../../shared/handed'
import type { Heard } from '../../shared/heard'
import { type Outgoing, sentWith } from '../../shared/useAttachments'
import { useOutputs } from '../../shared/useOutputs'
import { useDrafts } from '../../shared/useDrafts'
import { useStreamed } from '../../shared/useStreamed'
import { canPick } from '../../shared/agents'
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
} from '../../shared/items'
import { useUnstartedSend } from '../../shared/useUnstartedSend'
import { type Choice, moveTo, runningOn, startOf, upcomingOn } from '../../shared/models'
import type { Streamed } from '../../shared/thread'

const NO_WORKERS: ReadonlyArray<ProjectWorker> = []

/*
 * A project's Talk room: the coordinator's thread, with each task's card in
 * it, and what the person can do there: talk to the coordinator, pick the
 * agent it runs on, and change, hold or start a plan before it starts on its
 * own. Like a task's thread, it reads the newest page
 * once, then what changes: an item alone, or the thread's head. A card shows
 * a task that moves in threads of its own, so a change to any task of the
 * project reads the cards again; and an automation's card where it stands, so
 * a change to any of its automations, or a run of one, reads those again.
 */

/** How long changes are gathered before they are read. */
const GATHER = 25

/** What the person says, or hands over with: the one press `pending` is of. */
const SEND = 'send'

/**
 * What a cleared view, or a forgotten conversation, keeps: the cards that may still be open, as the runtime's rule for
 * what is carried in has it (`chatView.ts`). Whether each still is, the read after it says; the conversation goes at once.
 */
const MAY_STAY: ReadonlySet<ThreadItem['kind']> = new Set([
  'task',
  'issue_draft',
  'issue_changes',
  'question',
  'task_ask',
  'setting',
  'automation',
])

export interface ProjectModel {
  readonly project: ProjectSummary | null
  /** Its repositories as this Mac has them, each with its remote: what its header says it is made of. */
  readonly repositories: ReadonlyArray<ProjectRepository> | null
  /** The coordinator's thread: its head and the items read so far, oldest first. */
  readonly coordinator: CoordinatorSnapshot | null
  /** Text still streaming, by thread item: held apart, for what shows it to read (`useStreaming`). */
  readonly streaming: Heard<Streamed>
  /** The tasks the coordinator is drafting now, as far as written (useDrafts). */
  readonly drafts: ReadonlyArray<Draft>
  /** Commands' output as far as it has come, by their tool call's item, while they run: held apart, for what shows it to read (`usePrinted`). */
  readonly outputs: Heard<OutputSoFar>
  /** Agents that could work: signed in, or that don't say. */
  readonly agents: ReadonlyArray<AgentStatus>
  /** The agents have been read: none above then means none can work, not that none are known yet. */
  readonly agentsKnown: boolean
  readonly error: string | null
  /** What the person said is on its way, or the coordinator it starts: until the thread's head is read again after it. */
  readonly pending: boolean
  readonly loadingEarlier: boolean
  /** Rejects on failure; quiet keeps automatic reads from opening the global error notice. */
  readonly loadEarlier: (quiet?: boolean) => Promise<void>
  /** Says something to the coordinator, which starts it on `agentId` if it isn't running. */
  /** Tells the coordinator something, with any images; a coordinator not running starts as the person chose, when they did. */
  readonly say: (body: string, choice: Choice | null, images?: Outgoing) => Promise<boolean>
  readonly sayNow: (body: string, images?: Outgoing) => Promise<boolean>
  /**
   * Takes back a message still waiting its turn: out of the queue at once, false for one still on its way. Where the
   * coordinator already had it, it comes back as it was, the line says why, and `refused` is called, to put back what it
   * was taken for.
   */
  readonly takeBack: (itemId: string, refused?: () => void) => boolean
  /**
   * Says a message waiting its turn now, interrupting the coordinator: out of the queue, and said again, at once. Where the
   * coordinator already had it, it stays as it was, said why; where Althar didn't take it, `unsent` puts it back.
   */
  readonly sayQueuedNow: (itemId: string, body: string, images?: Outgoing, unsent?: () => void) => void
  readonly interrupt: () => Promise<void>
  /** Tries the coordinator's last turn again, where it failed: what the person said in it goes again. */
  readonly tryAgain: () => Promise<void>
  /** Has the coordinator compact its context, after what it was told before. */
  readonly compact: () => Promise<void>
  /** Clears the thread's view: it starts here, with what is still open carried in. The coordinator keeps the conversation. */
  readonly clearView: () => Promise<void>
  /** Reads the conversation before a cleared view in the thread's place, or goes back to now. */
  readonly showEarlier: (open: boolean) => Promise<void>
  /** Takes back a cleared view: the whole thread shows again. */
  readonly undoClearView: () => Promise<void>
  /** Ends the coordinator's session and deletes its conversation. It can't be undone. */
  readonly forgetConversation: () => Promise<void>
  /** Runs one of the project's runnables with no agent, its default without one: a task's worktree, or with none its default branch. Its card goes in the coordinator's thread. */
  /** Whether it went: false where the runtime refused it, saying why in the error. */
  readonly runProject: (taskId?: string | null, runnableId?: string | null, ref?: RunRef) => Promise<boolean>
  /** Runs one on a branch or a pull request, fetched by Althar, in a copy of its own, its card in the coordinator's thread; what went wrong is thrown, for its line to say. */
  readonly runRef: (runnableId: string, ref: RunRef) => Promise<void>
  readonly stopLaunch: (id: string) => Promise<void>
  readonly clearLaunch: (id: string) => Promise<void>
  /** Moves the running coordinator to another agent. */
  /** Puts the coordinator on the model and effort chosen; whether it was taken, for the picker to go back to what it was if not. */
  readonly choose: (choice: Choice) => Promise<boolean>
  /** Hands the conversation to another agent with what the person says, and any images: its first turn, after its brief. */
  readonly handOver: (choice: Choice, body: string, images?: Outgoing) => Promise<boolean>
  /** Answers the coordinator's question: what went wrong, in words, or null when it went through. */
  readonly answerQuestion: (attentionId: string, answers: Readonly<Record<string, FieldAnswer>>) => Promise<string | null>
  readonly workers: ReadonlyArray<ProjectWorker>
  /** The same, with how far they are known (`useProjectWorkersRead`). */
  readonly workersRead: ProjectWorkers
  /** Where it runs: a worker, any free one, or null for the home; absent, where it was placed before. */
  readonly startPlan: (planId: string, workerId?: string | null) => Promise<boolean>
  /** Stops a task waiting for another (tasks wait for their blockers). */
  readonly stopWaiting: (taskId: string, on: string) => Promise<void>
  /** Reopens a task, as one a plan waits for that was abandoned. */
  readonly reopenTask: (taskId: string) => Promise<void>
  /** Discards a task, from its card: the card shows it discarded at once, and as it was again where this fails, the line saying why. */
  readonly discardTask: (taskId: string) => Promise<void>
  readonly holdPlan: (planId: string) => Promise<void>
  /** Where a planned task runs once it starts: whether that went through. */
  readonly placePlan: (planId: string, workerId: string | null, chosenAt?: number) => Promise<boolean>
  readonly holdDraft: (threadId: string, key: string) => Promise<void>
  /** Stops a command a task's lead left running, which keeps a place the waiting plans wait for. */
  readonly stopBackground: (threadId: string, id: string) => Promise<void>
  readonly changePlan: (
    planId: string,
    steps: ReadonlyArray<PlanStep>,
    end?: TaskEnd | null,
    worksIn?: WorksIn,
    toward?: string | null,
  ) => Promise<void>
  /** Picks another preset for a plan before it starts, by name: its parts change to match. */
  readonly applyPreset: (planId: string, preset: string) => Promise<void>
  /** Holds the plan, makes a branch the remote doesn't have from the default branch, then points the plan at it (ADR-093). */
  readonly changePlanToNewBranch: (
    planId: string,
    steps: ReadonlyArray<PlanStep>,
    end: TaskEnd | null | undefined,
    repositoryId: string,
    branch: string,
  ) => Promise<void>
  readonly fileIssueDraft: (draftId: string) => Promise<void>
  readonly changeIssueDraft: (
    draftId: string,
    edit: { readonly title: string; readonly body: string; readonly labels: ReadonlyArray<string> },
  ) => Promise<void>
  readonly discardIssueDraft: (draftId: string) => Promise<void>
  readonly applyIssueChanges: (changesId: string) => Promise<void>
  readonly discardIssueChanges: (changesId: string) => Promise<void>
  /** From an issue card: issues filed and changed at once from now on, or each on a card first, said to the coordinator. */
  readonly preferIssueCards: (atOnce: boolean) => Promise<void>
  readonly dismissError: () => void
}

/** A thread not yet read has no items. */
const NO_ITEMS: ReadonlyArray<ThreadItem> = []

export const useProject = (projectId: string): ProjectModel => {
  const { client, cache } = useServices()
  const read = reads(client)
  // Only this project of the list: another's change draws nothing here.
  const listed = useQuery({
    ...read.projects(),
    select: useCallback((list: ProjectList) => list.projects.find((candidate) => candidate.id === projectId) ?? null, [projectId]),
  })
  const project = listed.data ?? null
  const repositories = useQuery(read.repositories(projectId)).data ?? null
  const thread = useQuery(read.coordinator(projectId))
  const readNow = thread.data ?? null
  const workersRead = useProjectWorkersRead(projectId)
  const workers = workersRead.workers ?? NO_WORKERS
  // What a clear or a forgotten conversation takes from the thread, gone from the press until the thread is read rewritten:
  // the view's version as it was pressed on, and what goes, by id.
  const [rewriting, setRewriting] = useState<{ readonly version: number; readonly gone: ReadonlySet<string> } | null>(null)
  if (rewriting !== null && readNow !== null && readNow.view.version !== rewriting.version) setRewriting(null)
  // The messages taken back from the queue, out of it at once, until a read of each says so.
  const [withdrawn, setWithdrawn] = useState<ReadonlySet<string>>(new Set())
  if (readNow !== null && withdrawn.size > 0) {
    const still = [...withdrawn].filter((id) =>
      readNow.items.some((item) => item.id === id && item.kind === 'user_message' && item.input?.state === 'queued'),
    )
    if (still.length !== withdrawn.size) setWithdrawn(new Set(still))
  }
  const coordinator = useMemo(
    () =>
      readNow === null || (rewriting === null && withdrawn.size === 0)
        ? readNow
        : {
            ...readNow,
            items: readNow.items.flatMap((item) =>
              rewriting?.gone.has(item.id) === true ? [] : withdrawn.has(item.id) ? takenBack([item], item.id) : [item],
            ),
          },
    [readNow, rewriting, withdrawn],
  )
  const status = useQuery(read.status()).data
  const agents = useMemo(() => status?.agents.filter(canPick) ?? [], [status])
  const [failed, setError] = useState<string | null>(null)
  const readFailure = thread.error ?? listed.error
  const error = failed ?? (readFailure === null ? null : messageOf(readFailure))
  // What is on its way to the runtime, by each press's key: how many of each.
  const [under, setUnder] = useState<ReadonlyMap<string, number>>(new Map())
  const [loadingEarlier, setLoadingEarlier] = useState(false)
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const [newest] = useState(() => newestReads('head'))
  const changed = useRef({ head: false, cards: false, automations: false, items: new Set<string>() })
  const threadId = coordinator?.threadId ?? null
  // What the coordinator's commands have printed so far, while they run.
  const outputs = useOutputs(threadId, coordinator?.items ?? NO_ITEMS, coordinator?.session?.turnRunning ?? false)
  // What it is still saying, while the window hears it.
  const streaming = useStreamed(threadId, coordinator?.items ?? NO_ITEMS, coordinator?.view)
  const drafts = useDrafts(threadId)

  /** Changes the coordinator's thread as the window keeps it; nothing before it is first read. */
  const setCoordinator = useCallback(
    (change: (current: CoordinatorSnapshot) => CoordinatorSnapshot) =>
      cache.setQueryData<CoordinatorSnapshot>(keys.coordinator(projectId), (current) =>
        current === undefined ? current : change(current),
      ),
    [cache, projectId],
  )

  // Hidden while its screen is kept (`KeptScreens`) as well as gone: the read it gathered for goes, and so does the timer,
  // or shown again it would gather what it hears for a read that never comes.
  useEffect(
    () => () => {
      clearTimeout(timer.current)
      timer.current = undefined
    },
    [],
  )

  const fail = useCallback((failure: unknown) => setError(messageOf(failure)), [])

  /** The version of the view the window holds now, for a read that lands later. */
  const viewVersion = useCallback(
    () => cache.getQueryData<CoordinatorSnapshot>(keys.coordinator(projectId))?.view.version,
    [cache, projectId],
  )

  /** What the window holds of the thread now, for a read that lands later. */
  const held = useCallback(() => cache.getQueryData<CoordinatorSnapshot>(keys.coordinator(projectId))?.items ?? [], [cache, projectId])

  // What a burst of changes touched (every card the coordinator's thread holds, as tasks move) is read in one call, and
  // shows in one write.
  const readItems = useCallback(
    (ids: Iterable<string>) => {
      const asked = [...ids]
      if (threadId === null || asked.length === 0) return Promise.resolve()
      const version = viewVersion()
      return newest.many(
        asked,
        client.getThreadItems(threadId, asked),
        // One the thread keeps for Althar alone is nothing to draw, and nothing wrong: it goes, if the window held it.
        (read) =>
          setCoordinator((current) => {
            const kept = current.items.filter((one) => read.get(one.id) !== null)
            // Read before the thread was rewritten: what it found is of another thread, and only what went, goes.
            if (version !== undefined && current.view.version !== version)
              return kept.length === current.items.length ? current : { ...current, items: kept }
            const found = [...read.values()].filter(
              (item): item is ThreadItem => item !== null && inView(current.view, current.items, item),
            )
            return { ...current, items: mergeItems(kept, found) }
          }),
        fail,
      )
    },
    [client, threadId, newest, viewVersion, fail, setCoordinator],
  )

  // What the coordinator was last picked to, until the thread says it: a pick made before the last one was taken goes from there.
  const lastPick = useRef<Choice | null>(null)
  /**
   * The thread's head again: the agent working, the one it would start on.
   * Its items stay as they are, but for those it may have moved on, read after
   * it and published with it: what still waits its turn, and what else is
   * asked. The thread never shows new work under an idle head, nor the turn
   * running while what it took still waits in the queue.
   */
  const readHead = useCallback(
    (also: Iterable<string> = []) =>
      newest(
        'head',
        client.getCoordinator({ projectId, limit: 0 }).finally(() => readItems(new Set([...also, ...waiting(held())]))),
        (head) =>
          cache.setQueryData<CoordinatorSnapshot>(keys.coordinator(projectId), (current) =>
            current === undefined
              ? head
              : // Its view is the one held while the thread was rewritten since: the whole thread is read for that, and takes the new.
                {
                  ...head,
                  view: head.view.version === current.view.version ? head.view : current.view,
                  items: current.items,
                  earlier: current.earlier,
                },
          ),
        fail,
      ),
    [client, cache, projectId, newest, readItems, held, fail],
  )

  const releaseUnstarted = useCallback(
    (moves: ReadonlyArray<string>) =>
      setCoordinator((current) => {
        if (current.session !== null) return current
        return { ...current, items: releasedReadings(current.items, moves) }
      }),
    [setCoordinator],
  )
  useUnstartedSend(coordinator?.session == null, coordinator?.items ?? NO_ITEMS, readHead, releaseUnstarted)

  /** The thread read whole again, as a clear or a forgotten conversation rewrote it: what is held of it before is not kept. */
  const readWhole = useCallback(
    () => cache.invalidateQueries({ queryKey: keys.coordinator(projectId), exact: true, refetchType: 'active' }),
    [cache, projectId],
  )

  /** Reads what the gathered changes touched. */
  const readChanged = useCallback(() => {
    timer.current = undefined
    const { head, cards, automations, items } = changed.current
    changed.current = { head: false, cards: false, automations: false, items: new Set() }
    if (threadId === null) return
    const read = new Set(items)
    if (cards) for (const item of held()) if (item.kind === 'task') read.add(item.id)
    // An automation's cards say where it stands, as it changes or runs.
    if (automations) for (const item of held()) if (item.kind === 'automation') read.add(item.id)
    void (head ? readHead(read) : readItems(read))
  }, [threadId, held, readHead, readItems])

  useWatch((event) => {
    // A command's output as far as it has come is useOutputs'; the coordinator leaves nothing running; plan usage is the plan gauge's and the pickers'.
    if (event._tag === 'Output' || event._tag === 'Background' || event._tag === 'PlanUsage') return
    // The tasks the coordinator is drafting, as far as written, are useDrafts'.
    if (event._tag === 'Drafting') return
    // Every run in the project, the tasks' too, whole each time, which the pill over the composer shows.
    if (event._tag === 'Launches') {
      if (event.projectId === projectId) setCoordinator((current) => ({ ...current, launches: event.launches }))
      return
    }
    // What it is still saying is useStreamed's; its terminals are the status line's.
    if (event._tag === 'Streaming' || event._tag === 'Terminals') return
    // How full the coordinator's context is, as it says: kept on its session, which the composer shows.
    if (event._tag === 'Context') {
      if (event.threadId === threadId)
        setCoordinator((current) =>
          current.session === null
            ? current
            : { ...current, session: { ...current.session, context: { used: event.used, size: event.size } } },
        )
      return
    }
    // Another window cleared the view or forgot the conversation: the thread is not the one held.
    if (event.threadId === threadId && event.aggregateType === 'thread') {
      void readWhole()
      return
    }
    if (event.threadId === threadId) {
      if (event.aggregateType === 'thread_item') changed.current.items.add(event.aggregateId)
      else changed.current.head = true
      // A message delivered changes its input, not its item: read again what still shows as queued.
      if (event.aggregateType === 'user_input') for (const id of waiting(held())) changed.current.items.add(id)
    } else if (event.aggregateType === 'connection') changed.current.head = true
    else if (event.projectId === projectId && CARDS.has(event.aggregateType)) changed.current.cards = true
    else if (event.projectId === projectId && AUTOMATIONS.has(event.aggregateType)) changed.current.automations = true
    else return
    timer.current ??= setTimeout(readChanged, GATHER)
  })

  const earlierRequest = useRef<{ id: string | undefined; promise: Promise<void> } | null>(null)
  const loadEarlier = useCallback(
    (quiet = false) => {
      if (earlierRequest.current?.id === coordinator?.threadId && earlierRequest.current) {
        const pending = earlierRequest.current.promise
        return quiet
          ? pending
          : pending.catch((error) => {
              fail(error)
              throw error
            })
      }
      const first = coordinator?.items[0]
      if (first === undefined || !coordinator?.earlier) return Promise.resolve()
      setLoadingEarlier(true)
      const version = coordinator.view.version
      const request = client
        .getCoordinator({ projectId, before: first.sequence, limit: PAGE })
        .then((page) => {
          // A page read before the view was cleared, opened, restored or wiped is of another thread, though the thread is the same.
          setCoordinator((current) =>
            current.threadId === page.threadId && current.view.version === version && page.view.version === version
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
      earlierRequest.current = { id: coordinator?.threadId, promise: request }
      return request
    },
    [client, projectId, coordinator, setCoordinator, fail],
  )

  /** Marks a press under way, or no longer, by its key. */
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

  /** Runs an action, says what went wrong if it did, and reads the thread's head again: under way by its own key meanwhile. */
  const act = useCallback(
    async (action: () => Promise<unknown>, which = 'act') => {
      setError(null)
      mark(which, 1)
      try {
        await action()
      } catch (failure) {
        fail(failure)
      } finally {
        // Done once the head is read again: what it started, such as the agent the person's message starts, shows as it goes on.
        await readHead()
        mark(which, -1)
      }
    },
    [readHead, fail, mark],
  )

  /**
   * An action that rewrites the thread: done, the thread is read whole again. One that takes the conversation from the
   * thread (`clears`) takes it at once, keeping what may still be open, until the thread is read rewritten; one that
   * fails puts it back.
   */
  const rewrite = (action: (threadId: string) => Promise<void>, clears = false) => {
    if (clears && readNow !== null) {
      const gone = readNow.items.flatMap((item) => (MAY_STAY.has(item.kind) ? [] : [item.id]))
      setRewriting((now) => ({ version: now?.version ?? readNow.view.version, gone: new Set([...(now?.gone ?? []), ...gone]) }))
    }
    return act(async () => {
      if (threadId === null) return
      try {
        await action(threadId)
      } catch (failure) {
        if (clears) setRewriting(null)
        throw failure
      }
      await readWhole()
    })
  }

  const send = (body: string, disposition: 'after_current' | 'interrupt_and_continue', images?: Outgoing) =>
    threadId === null ? Promise.resolve() : client.send({ threadId, body, disposition, ...sentWith(images) })

  /** What the person says shows at once, as the window's copy until the store's arrives; gone again if it fails. Whether Althar has it. */
  const shown = (
    text: string,
    disposition: 'after_current' | 'interrupt_and_continue',
    action: () => Promise<unknown>,
    images: Outgoing | undefined,
    queued = disposition === 'interrupt_and_continue' || queueShown(coordinator?.session ?? null, true, coordinator?.accepting),
  ) => {
    let id = ''
    setCoordinator((current) => {
      const next = sending(current.items, {
        text,
        queued,
        interrupting: disposition === 'interrupt_and_continue',
        ...(images?.dictated === true ? { dictated: true } : {}),
        ...(images === undefined ? {} : { pictures: images.pictures, files: images.attached }),
      })
      id = next.id
      return { ...current, items: next.items }
    })
    let accepted = true
    return act(async () => {
      try {
        await action()
        images?.onAccepted?.()
      } catch (failure) {
        accepted = false
        setCoordinator((current) => ({ ...current, items: unsent(current.items, id, text) }))
        throw failure
      }
    }, SEND).then(() => accepted)
  }

  /** Out of the queue at once, held so until a read of it says so; back as it was where the coordinator already had it. */
  const withdraw = (itemId: string) => setWithdrawn((now) => new Set([...now, itemId]))
  const restore = (itemId: string) =>
    setWithdrawn((now) => {
      const next = new Set(now)
      next.delete(itemId)
      return next
    })

  return {
    project,
    repositories,
    coordinator,
    streaming,
    drafts,
    outputs,
    agents,
    agentsKnown: status !== undefined,
    error,
    pending: under.has(SEND),
    loadingEarlier,
    loadEarlier,
    say: (body, choice, images) =>
      shown(
        body,
        'after_current',
        async () => {
          // The picked agent must be the one the coordinator starts on. A failed start must leave the note in the composer, not queue it and restore it for a duplicate send.
          if (threadId !== null && coordinator !== null && (coordinator.session === null || !coordinator.session.held) && choice !== null)
            await client.startSession(startOf(threadId, choice)).catch((failure: unknown) => {
              if (failure instanceof ApiError && failure.reason === 'SessionRunning') return
              fail(failure)
              throw failure
            })
          await send(body, 'after_current', images)
        },
        images,
      ),
    sayNow: (body, images) => shown(body, 'interrupt_and_continue', () => send(body, 'interrupt_and_continue', images), images),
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
    sayQueuedNow: (itemId, body, images, unsent) => {
      if (isSending(itemId) || threadId === null) return
      setError(null)
      withdraw(itemId)
      // Taken back first, so one the coordinator already read is never said twice: the copy shown goes, and it stays where it was.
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
          await send(body, 'interrupt_and_continue', images)
        },
        images,
      ).then((said) => {
        if (!said && taken) unsent?.()
      })
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    interrupt: () => act(async () => (threadId === null ? undefined : client.interrupt({ threadId }))),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    tryAgain: () => act(async () => (threadId === null ? undefined : client.tryAgain({ threadId }))),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    compact: () => act(async () => (threadId === null ? undefined : client.compactContext({ threadId }))),
    clearView: () => rewrite((id) => client.clearView({ threadId: id }), true),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    showEarlier: (open) => rewrite((id) => client.showEarlier({ threadId: id, open })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    undoClearView: () => rewrite((id) => client.undoClearView({ threadId: id })),
    forgetConversation: () => rewrite((id) => client.forgetConversation({ threadId: id }), true),
    // oxlint-disable-next-line althar/press-at-once -- Runs shows it starting from the press; this answers whether it went.
    runProject: async (taskId = null, runnableId = null, ref) => {
      let went = true
      await act(async () => {
        try {
          await client.runProject({ projectId, taskId, threadId, ...(runnableId === null ? {} : { runnableId }), ...ref })
        } catch (failure) {
          went = false
          throw failure
        }
      })
      return went
    },
    // oxlint-disable-next-line althar/press-at-once -- Runs shows it fetching from the press; this answers once the runtime has it, or why not.
    runRef: async (runnableId, ref) => {
      try {
        await client.runProject({ projectId, taskId: null, threadId, runnableId, ...ref })
      } finally {
        await readHead()
      }
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopLaunch: (id) => act(() => client.stopLaunch({ id })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    clearLaunch: (id) => act(() => client.clearLaunch({ id })),
    // oxlint-disable-next-line althar/press-at-once -- The picker shows the pick from the press, held until this answers whether it was taken.
    choose: async (choice) => {
      setError(null)
      let taken = true
      try {
        // As the cache has it now, not as this render had it: a head read may have landed since.
        const session = (cache.getQueryData<CoordinatorSnapshot>(keys.coordinator(projectId)) ?? coordinator)?.session
        // A session the runtime no longer holds can't be moved; the pick is applied when the person next says something. One taking it over is.
        if (threadId !== null && session != null && (session.held || session.handover === true)) {
          // From what it was last picked to, else what the runtime holds for its next turn, else what it is on.
          const from = lastPick.current ?? upcomingOn(session) ?? runningOn(session)
          // With it, or going to it with a switch asked for a moment ago: the same agent again keeps its session.
          const holding = lastPick.current ?? runningOn(session)
          lastPick.current = choice
          await moveTo(client, threadId, from, choice, holding)
        }
      } catch (failure) {
        fail(failure)
        taken = false
      }
      // The pick stands as the last until the head read has landed: one made before it goes from here, not from the thread as it was.
      try {
        await readHead()
      } finally {
        if (lastPick.current === choice) lastPick.current = null
      }
      return taken
    },
    handOver: (choice, body, images) =>
      shown(
        body,
        'after_current',
        async () => {
          if (threadId !== null)
            await client.switchAgent({
              ...startOf(threadId, choice),
              body,
              ...sentWith(images),
            })
        },
        images,
        false,
      ),
    answerQuestion: (attentionId, answers) =>
      client.answerQuestion({ attentionId, answers }).then(
        () => null,
        (failure: unknown) => messageOf(failure),
      ),
    workers,
    workersRead,
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    startPlan: async (planId, workerId) => {
      let accepted = false
      await act(async () => {
        await (workerId === undefined ? client.startPlan({ planId }) : client.startPlan({ planId, workerId }))
        accepted = true
      })
      return accepted
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopWaiting: (taskId, on) => act(() => client.stopWaiting({ taskId, on })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    reopenTask: (taskId) => act(() => client.reopenTask({ taskId })),
    discardTask: (taskId) =>
      client.abandonTask({ taskId }).catch((failure: unknown) => {
        fail(failure)
        throw failure
      }),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    holdPlan: (planId) => act(() => client.holdPlan({ planId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    placePlan: async (planId, workerId, chosenAt) => {
      let placed = false
      await act(async () => {
        await client.placePlan({ planId, workerId, ...(chosenAt === undefined ? {} : { chosenAt }) })
        placed = true
      })
      return placed
    },
    // Shown held at once by its card, which shows it as it was again where this fails, with the line saying why.
    holdDraft: (threadId, key) =>
      client.holdDraft({ threadId, key }).catch((failure: unknown) => {
        fail(failure)
        throw failure
      }),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopBackground: (threadId, id) => act(() => client.stopBackground({ threadId, id })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    changePlan: (planId, steps, end, worksIn, toward) =>
      act(() =>
        client.changePlan({
          planId,
          steps,
          ...(end === undefined ? {} : { end }),
          ...(worksIn === undefined ? {} : { worksIn }),
          ...(toward === undefined ? {} : { toward }),
        }),
      ),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    applyPreset: (planId, preset) => act(() => client.applyPreset({ planId, preset })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    changePlanToNewBranch: (planId, steps, end, repositoryId, branch) =>
      act(async () => {
        // Held first, so its countdown can't start it toward the old branch while the host makes the new one; it then
        // waits for the person's Start, pointed at it, or, where the host refused it, as it was, saying why.
        await client.holdPlan({ planId })
        const made = await client.createBranch({ projectId, repositoryId, branch })
        await client.changePlan({ planId, steps, ...(end === undefined ? {} : { end }), toward: made })
      }),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    fileIssueDraft: (draftId) => act(() => client.fileIssueDraft({ draftId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    changeIssueDraft: (draftId, edit) => act(() => client.changeIssueDraft({ draftId, ...edit })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    discardIssueDraft: (draftId) => act(() => client.discardIssueDraft({ draftId })),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    applyIssueChanges: (changesId) => act(() => client.applyIssueChanges({ changesId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    discardIssueChanges: (changesId) => act(() => client.discardIssueChanges({ changesId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    preferIssueCards: (atOnce) => act(() => (threadId === null ? Promise.resolve() : client.preferIssueCards({ threadId, atOnce }))),
    dismissError: () => setError(null),
  }
}
