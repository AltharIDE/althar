import { useQuery } from '@tanstack/react-query'
import { useCallback, useMemo, useState } from 'react'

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
import { usePress } from '../../data/press'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/services'
import { useConversation } from '../../shared/conversation/useConversation'
import { type ProjectWorkers, useProjectWorkersRead } from '../../shared/useProjectWorkers'
import type { OutputSoFar } from '../../shared/handed'
import type { Heard } from '../../shared/heard'
import { type Outgoing, sentWith } from '../../shared/useAttachments'
import { useDrafts } from '../../shared/useDrafts'
import { canPick } from '../../shared/agents'
import { type Choice, startOf } from '../../shared/models'
import type { Streamed } from '../../shared/thread'

const NO_WORKERS: ReadonlyArray<ProjectWorker> = []

/*
 * A project's Talk room: the coordinator's conversation, as every thread
 * with a composer has it (shared/conversation: its thread, what the person
 * says to the coordinator, and the agent it runs on), with each task's card
 * in it, and what is the room's own: changing, holding or starting a plan
 * before it starts on its own, and clearing the thread's view. A card shows
 * a task that moves in threads of its own, so a change to any task of the
 * project reads the cards again; and an automation's card where it stands,
 * so a change to any of its automations, or a run of one, reads those again.
 * Another window's clear, or a forgotten conversation, reads it whole.
 */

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
  const threadId = thread.data?.threadId ?? null
  const workersRead = useProjectWorkersRead(projectId)
  const workers = workersRead.workers ?? NO_WORKERS

  /** The thread read whole again, as a clear or a forgotten conversation rewrote it: what is held of it before is not kept. */
  const readWhole = useCallback(
    () => cache.invalidateQueries({ queryKey: keys.coordinator(projectId), exact: true, refetchType: 'active' }),
    [cache, projectId],
  )

  // Its conversation: the coordinator's thread as the window keeps it, what the person says to it, and who it runs on
  // (shared/conversation).
  const conversation = useConversation<CoordinatorSnapshot>({
    key: keys.coordinator(projectId),
    thread,
    threadId,
    head: () => client.getCoordinator({ projectId, limit: 0 }),
    page: (before) => client.getCoordinator({ projectId, before, limit: PAGE }),
    version: (snapshot) => snapshot.view.version,
    view: (snapshot) => snapshot.view,
    // Its view is the one held while the thread was rewritten since: the whole thread is read for that, and takes the new.
    over: (head, held) =>
      held === undefined
        ? head
        : { ...head, view: head.view.version === held.view.version ? head.view : held.view, items: held.items, earlier: held.earlier },
    headOf: (snapshot) => snapshot.view,
    hear: (event, _held, setSnapshot) => {
      // Every run in the project, the tasks' too, whole each time, which the pill over the composer shows.
      if (event._tag === 'Launches') {
        if (event.projectId === projectId) setSnapshot((current) => ({ ...current, launches: event.launches }))
        return true
      }
      if (event._tag !== 'Changed') return undefined
      if (event.threadId === threadId) {
        if (event.aggregateType !== 'thread') return undefined
        // Another window cleared the view or forgot the conversation: the thread is not the one held.
        void readWhole()
        return true
      }
      if (event.aggregateType === 'connection') return 'head'
      // A card shows a task that moves in threads of its own: a change to any task of the project reads the cards again.
      if (event.projectId === projectId && CARDS.has(event.aggregateType)) return 'task'
      // An automation's cards say where it stands, as it changes or runs.
      if (event.projectId === projectId && AUTOMATIONS.has(event.aggregateType)) return 'automation'
      return undefined
    },
    pickStarts: false,
  })
  const { setError, mark, fail, readHead, confirm, shown } = conversation.tools
  const readNow = conversation.snapshot
  // What a clear or a forgotten conversation takes from the thread, gone from the press until the thread is read rewritten:
  // the view's version as it was pressed on, and what goes, by id.
  const [rewriting, setRewriting] = useState<{ readonly version: number; readonly gone: ReadonlySet<string> } | null>(null)
  if (rewriting !== null && readNow !== null && readNow.view.version !== rewriting.version) setRewriting(null)
  const coordinator = useMemo(
    () =>
      readNow === null || rewriting === null
        ? readNow
        : { ...readNow, items: readNow.items.filter((item) => !rewriting.gone.has(item.id)) },
    [readNow, rewriting],
  )
  const status = useQuery(read.status()).data
  const agents = useMemo(() => status?.agents.filter(canPick) ?? [], [status])
  const error = conversation.error ?? (listed.error === null ? null : messageOf(listed.error))
  const drafts = useDrafts(threadId)
  // The coordinator's own presses, each its own: what fails is taken back whichever it was.
  const pressed = usePress()

  /**
   * Runs an action as a press (data/press.ts), as its conversation runs its own: says what went wrong if it did, and reads
   * the thread's head again, under way by its own key meanwhile: what it started, such as the agent the person's message
   * starts, shows as it goes on.
   */
  const act = useCallback(
    async (action: () => Promise<unknown>, which = 'act') => {
      let press = 0
      await pressed({
        show: (at) => {
          setError(null)
          mark(which, 1)
          press = at
        },
        send: action,
        back: (failure) => fail(failure),
      })
      await confirm(which, press)
    },
    [pressed, setError, mark, fail, confirm],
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

  return {
    project,
    repositories,
    coordinator,
    streaming: conversation.streaming,
    drafts,
    outputs: conversation.outputs,
    agents,
    agentsKnown: status !== undefined,
    error,
    pending: conversation.pending,
    loadingEarlier: conversation.loadingEarlier,
    loadEarlier: conversation.loadEarlier,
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
    sayNow: conversation.sendNow,
    takeBack: conversation.takeBack,
    sayQueuedNow: conversation.sendQueuedNow,
    interrupt: conversation.interrupt,
    tryAgain: conversation.tryAgain,
    compact: conversation.compact,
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
    choose: conversation.choose,
    handOver: conversation.handOver,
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
    dismissError: conversation.dismissError,
  }
}
