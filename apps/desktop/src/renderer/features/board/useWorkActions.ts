import { words } from '@althar/words'
import { type Dispatch, type SetStateAction, useCallback, useMemo, useState } from 'react'

import type { Edit } from '@althar/client-store'
import { ApiError, type AlwaysScope, type BoardTask, type CardObject, refusedAs } from '@althar/contracts'

import { messageOf, newCommandId, type OnePress, type StuckAnswer } from '../../data/client'
import { useMerge, useMerging } from '../../data/merges'
import { useServices } from '../../data/Services'
import { settledCard } from '../../data/synced'
import { unmovedWhy } from '../../shared/calls/calls'
import { headsOf } from '../../shared/merges/mergeHere'
import { planIt } from '../../shared/composer/planIt'

/*
 * What the person does from a dock, on the board or the home: answer a call,
 * accept a pull request by merging it, push what the lead committed, merge
 * work that ended on its branch here, open its pull request, send the work
 * back to its lead with a note, or settle a finished task that isn't a
 * change (Done) or keep it for later. Each says what went wrong, if it did.
 * Each that settles a card in one press is kept on this computer as so
 * (DEV-173), to count what Needs you held that wasn't a decision.
 *
 * Done, Keep and Abandon move the card from the press, held over it in the
 * window's store until what the press caused arrives (data/synced.ts); one
 * the runtime answered without moving comes back, saying so. The others'
 * cards stay busy from the press until its answer.
 */

/** What went wrong with a task's last push or merge. */
export interface ActionFailure {
  readonly action: 'push' | 'merge' | 'ship' | 'other'
  readonly message: string
}

export interface WorkActions {
  readonly error: string | null
  /** What last failed for each task, which action it was, and why, for its own card to say; a task's is cleared when it is tried again, and no other's. */
  readonly failed: Readonly<Record<string, ActionFailure>>
  /** The tasks being merged: their pull requests, wherever in the window Merge was pressed, or their branches here. */
  readonly merging: ReadonlySet<string>
  /** Of those, the tasks going into their branch's merge queue, there from just after the press. */
  readonly queuing: ReadonlySet<string>
  /** The tasks a note is on its way back to. */
  readonly sending: ReadonlySet<string>
  /** The tasks whose pull requests are being opened. */
  readonly opening: ReadonlySet<string>
  /** The tasks whose commits are being pushed. */
  readonly pushing: ReadonlySet<string>
  /** The tasks being shipped: what waits on their branch, reviewed first where their plan says, then sent up. */
  readonly shipping: ReadonlySet<string>
  /** The tasks whose review after a merge the person is answering, Fix it or Leave it. */
  readonly answeringAfterMerge: ReadonlySet<string>
  /** The tasks being marked done or kept for later. */
  readonly settling: ReadonlySet<string>
  /** The tasks whose conflict the lead is being asked to resolve, by the person's Resolve now. */
  readonly resolving: ReadonlySet<string>
  /** Resolve now: a task's conflict asked of its lead, whatever kept it from being asked; whether it went through. */
  readonly resolveNow: (taskId: string) => Promise<boolean>
  /** Settles a finished task that isn't a change as Done; whether it went through. */
  readonly markDone: (taskId: string) => Promise<boolean>
  /** Abandons a task, asked first by the caller: a plan up next that hasn't begun, from its row's menu; whether it went through. */
  readonly abandon: (taskId: string) => Promise<boolean>
  /** Takes a finished task that isn't a change out of Needs you, kept for later; whether it went through. */
  readonly keep: (taskId: string) => Promise<boolean>
  /** Merges a ready task's pull request at the head the person saw; whether it went through. */
  readonly merge: (taskId: string, head: string, url?: string, bypassQueue?: boolean) => Promise<boolean>
  /** Merges a ready task's repositories without a pull request into their default branches here, up to the heads the dock showed; whether it went through. */
  readonly mergeHere: (task: BoardTask) => Promise<boolean>
  /** Pushes a task's branch to its pull request, up to the commit the person saw; whether it went through. */
  readonly push: (taskId: string, head: string, url?: string) => Promise<boolean>
  /** Ships what waits on a task's branch for Ship; whether Althar took it. */
  readonly ship: (taskId: string) => Promise<boolean>
  /** Fix it, on what a review after a merge found: the lead takes the findings, and its fix ships after the merged pull request. */
  readonly fixAfterMerge: (taskId: string) => Promise<boolean>
  /** Leave it, on what a review after a merge found: the findings close. */
  readonly leaveAfterMerge: (taskId: string) => Promise<boolean>
  /** Sends a ready task back to its lead with a note, starting the lead again if it stopped; whether it went through. `onePress` where the note is the card's own, as Carry on's. */
  readonly sendBack: (task: BoardTask, note: string, onePress?: boolean) => Promise<boolean>
  /** Opens the pull request of a task whose work ended on its branch. */
  readonly openChange: (taskId: string) => Promise<boolean>
  /** Answers a call; with `always`, kept in the project's rules by that scope. Whether it went through. */
  readonly answer: (attentionId: string, decision: 'allow' | 'reject', reason?: string, always?: AlwaysScope) => Promise<boolean>
  /** Answers a stuck step's card. Whether it went through. */
  readonly answerStuck: (attentionId: string, answer: StuckAnswer) => Promise<boolean>
  readonly fixWithCoordinator: (attentionId: string) => Promise<boolean>
  /** Says what went wrong reading what the actions act on. */
  readonly fail: (failure: unknown) => void
  readonly dismissError: () => void
}

/** Where a task's card is in Needs you: a call waits on the person, or its work is ready (`lanesOf`). */
const NEEDS_YOU: ReadonlySet<BoardTask['phase']> = new Set(['waiting', 'ready'])

/** Where Done and Keep for later move a card: settled, or kept for later, as the runtime's card then says. */
type Settling = Extract<BoardTask['phase'], 'settled' | 'kept'>

/** Where a press moved a card, and, abandoned, that it was: Settled says so, not Done. */
interface Moved {
  readonly to: Settling
  readonly state?: 'abandoned'
}

/** A card as a press that settles it, or keeps it for later, shows it: moved there from the press, until the workspace says it. */
const movedTo =
  (to: Moved) =>
  (card: CardObject): CardObject =>
    card.task === null
      ? card
      : {
          ...card,
          settled: to.to === 'settled',
          task: {
            ...card.task,
            phase: to.to,
            ...(to.state === undefined ? {} : { state: to.state }),
            ...(to.to === 'settled' ? { settledAt: new Date().toISOString() } : {}),
          },
        }

/**
 * What the actions act on: the tasks shown, by which a merge that went through shows as merging until it reads so, and
 * a card's call is counted where it was in Needs you as it was pressed.
 */
export const useWorkActions = (tasks: ReadonlyArray<BoardTask> | null = null): WorkActions => {
  const { client, synced } = useServices()
  const [error, setError] = useState<string | null>(null)
  const [failed, setFailed] = useState<WorkActions['failed']>({})
  // Merging here is this screen's; a pull request's merge is the window's, wherever it was pressed.
  const [mergingHere, setMerging] = useState<ReadonlySet<string>>(new Set())
  const merge = useMerge()
  const merges = useMerging(tasks)
  const merging = useMemo(
    () => (mergingHere.size === 0 ? merges.merging : new Set([...merges.merging, ...mergingHere])),
    [merges.merging, mergingHere],
  )
  const failures = useMemo(
    () => ({
      ...Object.fromEntries(Object.entries(merges.failed).map(([taskId, message]) => [taskId, { action: 'merge', message } as const])),
      ...failed,
    }),
    [merges.failed, failed],
  )
  const [sending, setSending] = useState<ReadonlySet<string>>(new Set())
  const [opening, setOpening] = useState<ReadonlySet<string>>(new Set())
  const [pushing, setPushing] = useState<ReadonlySet<string>>(new Set())
  const [shipping, setShipping] = useState<ReadonlySet<string>>(new Set())
  const [answeringAfterMerge, setAnsweringAfterMerge] = useState<ReadonlySet<string>>(new Set())
  const [settling, setSettling] = useState<ReadonlySet<string>>(new Set())
  const [resolving, setResolving] = useState<ReadonlySet<string>>(new Set())
  const fail = useCallback((failure: unknown) => setError(messageOf(failure)), [])
  /** Whether a task's card is in Needs you as it is pressed, as last shown: Done on one kept for later settles none there. */
  const inNeeds = useCallback((taskId: string) => NEEDS_YOU.has(tasks?.find((task) => task.taskId === taskId)?.phase ?? 'settled'), [tasks])
  // Kept by the way: what fails to keep it changes nothing the person sees. A task's press counts where its card was in Needs
  // you before it was pressed (`from`); a call's always is.
  const pressed = useCallback(
    (from: boolean, through: boolean, press: OnePress) => {
      if (from && through) void client.settledWithOnePress(press).catch(() => {})
      return through
    },
    [client],
  )

  /**
   * Runs an action, marking the task busy with it meanwhile (each task on its own, so cards act side by side); whether it
   * went through. Each is a press held over the store under its command's id until what it caused arrives, a change that
   * names it, so the card is busy until it shows what the press did. One that moves its card at once (`to`) shows it moved
   * from the press; one the runtime answered without moving comes back, saying so.
   */
  const busy = useCallback(
    async (
      mark: Dispatch<SetStateAction<ReadonlySet<string>>>,
      taskId: string,
      act: (commandId: string) => Promise<unknown>,
      action: 'push' | 'merge' | 'ship' | 'other' = 'other',
      to?: Moved,
    ) => {
      const set = (on: boolean) =>
        mark((now) => {
          const next = new Set(now)
          if (on) next.add(taskId)
          else next.delete(taskId)
          return next
        })
      set(true)
      setError(null)
      setFailed(({ [taskId]: _, ...rest }) => rest)
      const commandId = newCommandId()
      // One that moves its card shows it moved from the press, held over it in the store until what it caused arrives.
      const edits: ReadonlyArray<Edit> =
        to === undefined ? [] : [{ kind: 'card', id: taskId, to: (card) => (card?.kind === 'card' ? movedTo(to)(card) : null) }]
      const sent = synced.press({ commandId, edits }, () => act(commandId))
      try {
        let lost: unknown
        await sent.catch((failure: unknown) => {
          // Refused, the store took it back; lost on the way, it holds it until the workspace says whether it ran.
          if (!synced.screens.pressesHeld().getSnapshot().has(commandId)) throw failure
          lost = failure
        })
        // As the workspace has it once the press is let go: one it didn't move comes back, saying so, or why it was lost.
        const now = (await settledCard(synced, commandId, taskId))?.task
        if (to !== undefined && now != null && now.phase !== to.to)
          throw (
            lost ?? new ApiError({ reason: 'Unchanged', message: unmovedWhy({ phase: now.phase, pullOpen: now.change?.state === 'open' }) })
          )
        // One that moves nothing says nothing of whether it ran: as lost.
        if (to === undefined && lost !== undefined) throw lost
        return true
      } catch (failure) {
        fail(failure)
        setFailed((now) => ({ ...now, [taskId]: { action, message: messageOf(failure) } }))
        return false
      } finally {
        set(false)
      }
    },
    [fail, synced],
  )

  /** Done, Keep for later or Abandon: the card moved from the press, until what it caused arrives. */
  const settle = useCallback(
    (taskId: string, to: Settling, act: (commandId: string) => Promise<unknown>, state?: Moved['state']) =>
      busy(setSettling, taskId, act, 'other', state === undefined ? { to } : { to, state }),
    [busy],
  )

  return {
    error,
    failed: failures,
    merging,
    queuing: merges.queuing,
    sending,
    opening,
    pushing,
    shipping,
    answeringAfterMerge,
    settling,
    resolving,
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: its card busy from the press, it shows once the store has what it changed.
    resolveNow: useCallback(
      async (taskId) =>
        pressed(inNeeds(taskId), await busy(setResolving, taskId, (commandId) => client.resolveConflictsNow({ commandId, taskId })), {
          taskId,
          action: 'resolve',
        }),
      [busy, client, pressed, inNeeds],
    ),
    markDone: useCallback(
      async (taskId) => {
        const from = inNeeds(taskId)
        return pressed(from, await settle(taskId, 'settled', (commandId) => client.markTaskDone({ commandId, taskId })), {
          taskId,
          action: 'done',
        })
      },
      [settle, client, pressed, inNeeds],
    ),
    // Asked first by the caller, it moves at once; not a card of Needs you, so not a press kept as one.
    abandon: useCallback(
      (taskId) => settle(taskId, 'settled', (commandId) => client.abandonTask({ commandId, taskId }), 'abandoned'),
      [settle, client],
    ),
    keep: useCallback(
      async (taskId) => {
        const from = inNeeds(taskId)
        return pressed(from, await settle(taskId, 'kept', (commandId) => client.keepTaskForLater({ commandId, taskId })), {
          taskId,
          action: 'keep',
        })
      },
      [settle, client, pressed, inNeeds],
    ),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host or git, its card busy from the press: what it did is theirs to say.
    mergeHere: useCallback(
      (task) =>
        busy(setMerging, task.taskId, (commandId) => client.mergeHere({ commandId, taskId: task.taskId, heads: headsOf(task.here) })),
      [busy, client],
    ),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host or git, its card busy from the press: what it did is theirs to say.
    push: useCallback(
      async (taskId, head, url) =>
        pressed(
          inNeeds(taskId),
          await busy(
            setPushing,
            taskId,
            (commandId) => client.push({ commandId, taskId, head, ...(url === undefined ? {} : { url }) }),
            'push',
          ),
          { taskId, action: 'push' },
        ),
      [busy, client, pressed, inNeeds],
    ),
    // Ship is the push the person's tweaks wait for: kept as one, as Push is.
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host or git, its card busy from the press: what it did is theirs to say.
    ship: useCallback(
      async (taskId) =>
        pressed(inNeeds(taskId), await busy(setShipping, taskId, (commandId) => client.ship({ commandId, taskId }), 'ship'), {
          taskId,
          action: 'push',
        }),
      [busy, client, pressed, inNeeds],
    ),
    // What a review after a merge found: the person's Fix it or Leave it, each the one decision it waited on.
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: its card busy from the press, it shows once the store has what it changed.
    fixAfterMerge: useCallback(
      async (taskId) =>
        pressed(inNeeds(taskId), await busy(setAnsweringAfterMerge, taskId, (commandId) => client.fixAfterMerge({ commandId, taskId })), {
          taskId,
          action: 'resolve',
        }),
      [busy, client, pressed, inNeeds],
    ),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: its card busy from the press, it shows once the store has what it changed.
    leaveAfterMerge: useCallback(
      async (taskId) =>
        pressed(inNeeds(taskId), await busy(setAnsweringAfterMerge, taskId, (commandId) => client.leaveAfterMerge({ commandId, taskId })), {
          taskId,
          action: 'done',
        }),
      [busy, client, pressed, inNeeds],
    ),
    // Its card says why it didn't merge (`failures`), as the window keeps it.
    // oxlint-disable-next-line althar/press-at-once -- The window's record of the merge shows it Merging from the press, wherever it was pressed (data/merges.ts).
    merge: useCallback(
      async (taskId, head, url, bypassQueue) => {
        setError(null)
        setFailed(({ [taskId]: _, ...rest }) => rest)
        const from = inNeeds(taskId)
        try {
          await merge({ taskId, head, url, ...(bypassQueue ? { bypassQueue: true } : {}) })
          return pressed(from, true, { taskId, action: 'merge' })
        } catch (failure) {
          fail(failure)
          return false
        }
      },
      [merge, fail, pressed, inNeeds],
    ),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: its card busy from the press, it shows once the store has what it changed.
    sendBack: useCallback(
      async (task, note, onePress = false) => {
        const from = inNeeds(task.taskId)
        const through = await busy(setSending, task.taskId, async (commandId) => {
          const head = await client.getThread({ threadId: task.threadId, limit: 0 })
          const restarting = head.session === null || !head.session.held
          // The lead as the thread has it now, not as the card was read: it may have changed since.
          const lead = head.task.lead?.agentId ?? null
          // A draft whose plan never came has no lead to carry on, and nothing to start: the coordinator is asked to plan it.
          if (head.task.state === 'draft' && head.task.planId === null && lead === null) {
            const coordinator = await client.getCoordinator({ projectId: head.project.id, limit: 0 })
            await client.send({ commandId, threadId: coordinator.threadId, body: planIt(head.task), disposition: 'after_current' })
            return
          }
          // A thread the runtime no longer holds can't take it — its recorded session may be stale or dead — so the lead starts again on the agent that led it.
          // A held thread takes the note itself: running, after the current turn; between turns, now. With no lead to start, the person is told why.
          if (restarting && lead === null)
            throw new ApiError({
              reason: 'NoLead',
              message: words.app.projects.workActions.noLead,
            })
          await client.send({ commandId, threadId: task.threadId, body: note, disposition: 'after_current' })
          // Stopped in the middle of its step, the task carries that step on, as its own screen does: its run goes on too, so
          // nothing reads it as stopped while its lead works, and its time runs from now.
          if (head.task.actions.includes('resume')) await client.resumeTask({ taskId: task.taskId })
          else if (restarting && lead !== null)
            await client.startSession({ threadId: task.threadId, agentId: lead }).catch((failure: unknown) => {
              // Another start took over after the read: the queued note will go to that session.
              if (refusedAs(failure, 'SessionRunning')) return
              // The note stays queued: say so, and why the lead didn't start.
              setError(words.app.projects.workActions.queuedNotStarted(messageOf(failure)))
            })
        })
        return onePress ? pressed(from, through, { taskId: task.taskId, action: 'carry_on' }) : through
      },
      [busy, client, pressed, inNeeds],
    ),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host or git, its card busy from the press: what it did is theirs to say.
    openChange: useCallback((taskId) => busy(setOpening, taskId, (commandId) => client.openChange({ commandId, taskId })), [busy, client]),
    // oxlint-disable-next-line althar/press-at-once -- The kit's card shows the answer from the press; this says whether it went through.
    answer: useCallback(
      (attentionId, decision, reason, always) =>
        client
          .answer({ attentionId, decision, ...(reason === undefined ? {} : { reason }), ...(always === undefined ? {} : { always }) })
          .then(
            // Answered as it stands, with nothing written: one press.
            () => (reason === undefined ? pressed(true, true, { attentionId, action: decision }) : true),
            (failure: unknown) => {
              fail(failure)
              return false
            },
          ),
      [client, fail, pressed],
    ),
    answerStuck: useCallback(
      (attentionId, answer) =>
        client.answerStuck({ attentionId, answer }).then(
          () => true,
          (failure: unknown) => {
            fail(failure)
            return false
          },
        ),
      [client, fail],
    ),
    fixWithCoordinator: useCallback(
      (attentionId) =>
        client.fixWithCoordinator({ attentionId }).then(
          () => true,
          (failure: unknown) => {
            fail(failure)
            return false
          },
        ),
      [client, fail],
    ),
    fail,
    dismissError: useCallback(() => setError(null), []),
  }
}
