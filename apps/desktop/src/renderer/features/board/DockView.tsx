import { useQuery } from '@tanstack/react-query'
import { useEffect } from 'react'

import type { AgentStatus, BoardTask, ThreadSnapshot } from '@althar/contracts'
import { AcceptPeek, Dock, type PeekStep, WorkPeek } from '@althar/ui/dock'
import { TaskStatus, TrackStep } from '@althar/ui/foundations'
import { ActionButton, Problem } from '@althar/ui/primitives'

import { mergeStandingOf, usePressedMerges } from '../../data/merges'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { externalWaitWords, queuedWords, reconnectsWords, waitsWords } from '../../shared/models/agents'
import { useModelNames } from '../../shared/models/modelNames'
import { callKindOf, whereOf } from '../../shared/calls/calls'
import { checkOf } from '../../shared/tasks/checks'
import { mergeHereLabel } from '../../shared/merges/mergeHere'
import { productBrand, productName } from '../../shared/words/products'
import { goingUp, personPushes } from '../../shared/tasks/standing'
import { ago, clock } from '../../shared/words/time'
import { PermissionCall } from '../task/calls/PermissionCall'
import { StuckCall } from '../task/calls/StuckCall'
import { text as boardText, type DockTarget, trackOf } from './BoardView'
import s from './Board.module.css'
import { startsWhenFree, waitsUpNext } from './lanes'
import { type BoardModel, headVersion } from './useBoard'

/*
 * The dock beside the board: what you opened from it, to answer or accept
 * without leaving. A call is answered here as in its task. Work ready to
 * accept shows its pull request, files and checks, and is merged, or sent
 * back to its lead with a note; work that ended on its branch can open its
 * pull request. Anything else shows its steps, and its task is a click away.
 */

export const text = {
  label: 'Beside the board',
  phase: {
    drafting: 'Being planned',
    planned: 'Up next',
    held: 'Up next',
    running: 'Running',
    waiting: 'Running',
    stopped: 'Stopped',
    ready: 'Ready',
    kept: 'Kept for later',
    settled: 'Settled',
  } satisfies Record<BoardTask['phase'], string>,
  openTask: 'Open the task',
  review: 'Review the changes',
  openChange: 'Open a pull request',
  openNewChange: 'Open a new pull request',
  stepNote: { now: 'now', done: 'done' },
}

/** A task's steps, as the dock lists them: done, the one it is on, and those to come. */
const stepsOf = (task: BoardTask): ReadonlyArray<PeekStep> => {
  const { steps, at, done } = trackOf(task)
  // Merging, or in its merge queue, its steps are all done: its merge is what is left, and the words say so.
  const finished = done || task.phase === 'ready' || task.phase === 'settled'
  // A plan that hasn't started has all its steps to come; one under way that waits to go on still has the one it is on.
  const waiting = task.phase === 'planned' || task.phase === 'held' || startsWhenFree(task)
  return steps.map((label, index) => ({
    label,
    state: waiting ? TrackStep.Next : finished || index < at ? TrackStep.Done : index === at ? TrackStep.Now : TrackStep.Next,
  }))
}

/**
 * A task's head as the board stood (`headVersion`): its files, for accepting.
 * Read ahead with the board (`useBoard`), so the dock opens with it; until a
 * newer one is read, the last one shows, or the thread as the window last
 * read it.
 */
export const useHead = (threadId: string | null, version: string) => {
  const { client, cache } = useServices()
  const read = useQuery({
    ...reads(client).head(threadId ?? '', version),
    enabled: threadId !== null,
    placeholderData: (previous) => previous ?? (threadId === null ? undefined : cache.getQueryData<ThreadSnapshot>(keys.thread(threadId))),
  })
  const head = read.data ?? null
  return head?.task.id === undefined || threadId === null ? null : head
}

/** Reads ahead the thread of what the dock shows, so opening its task from there is instant. */
const useThreadAhead = (threadId: string | null) => {
  const { client, cache } = useServices()
  useEffect(() => {
    if (threadId !== null) void cache.prefetchQuery(reads(client).thread(threadId))
  }, [client, cache, threadId])
}

export function DockView({
  label = text.label,
  target,
  model,
  agents,
  project,
  now,
  onClose,
  onTask,
  onChanges,
}: {
  /** What the dock is called, for its landmark: beside the board, unless told. */
  label?: string
  target: DockTarget
  model: BoardModel
  agents: ReadonlyArray<AgentStatus>
  project: string
  now: string
  onClose: () => void
  onTask: (threadId: string) => void
  /** Opens a task's changes over the window, on a file or the first. */
  onChanges: (task: BoardTask, path?: string) => void
}) {
  const board = model.board
  const call = target.kind === 'call' ? board?.calls.find((candidate) => candidate.id === target.id) : undefined
  const task = target.kind === 'task' ? board?.tasks.find((candidate) => candidate.taskId === target.id) : undefined
  const head = useHead(
    task?.phase === 'ready' && task.change?.state === 'open' ? task.threadId : null,
    board === null || task === undefined ? '' : headVersion(board, task),
  )
  useThreadAhead(call?.threadId ?? task?.threadId ?? null)
  const named = useModelNames()
  // Its pull request's merge as the window keeps it, wherever pressed: a bypass under way stays Merging, not In the queue.
  const pressed = usePressedMerges(task?.change == null ? null : [task.change])
  const name = (id: string | null) => agents.find((agent) => agent.id === id)?.name ?? id ?? ''
  const open = (threadId: string) => (
    <div className={s.actions}>
      <ActionButton icon="arrow" onClick={() => onTask(threadId)}>
        {text.openTask}
      </ActionButton>
    </div>
  )

  if (call !== undefined) {
    const stuck = call.stuck
    return (
      <Dock label={label} name={callKindOf(call)} sub={`${whereOf(call)} · ${ago(call.createdAt, new Date(now))}`} call onClose={onClose}>
        {/* A question is answered where it was asked: the task opens to it. */}
        {call.kind === 'question' ? null : stuck === null ? (
          // Opened on the call, to answer it: Enter does.
          <PermissionCall request={call} project={project} onAnswer={model.answer} focusOnMount />
        ) : (
          <StuckCall
            request={call}
            stuck={stuck}
            agents={agents}
            agentName={name}
            onAnswer={(id, answer) => void model.answerStuck(id, answer)}
            onFixWithCoordinator={model.fixWithCoordinator}
          />
        )}
        {open(call.threadId)}
      </Dock>
    )
  }

  if (task === undefined) return null
  const lead = named(task.lead, task.leadModel)
  // Its branch names it; a task without one, its slug.
  const sub = task.branch ?? task.slug
  const change = task.change

  // Ready with its pull request open, it is accepted here; one merged or closed, with commits after it, opens a new one below.
  if (task.phase === 'ready' && change !== null && change.state === 'open') {
    const brand = productBrand(change.product)
    return (
      <Dock label={label} name={text.phase.ready} sub={sub} onClose={onClose}>
        <AcceptPeek
          title={task.title}
          {...(task.summary === null ? {} : { because: task.summary.split('\n')[0] ?? '' })}
          repo={change.repository}
          number={change.number}
          host={{ name: productName(change.product), ...(brand === undefined ? {} : { brand }) }}
          url={change.url}
          lead={lead}
          files={(head?.task.files ?? []).map((file) => ({ path: file.path, add: file.add, del: file.del }))}
          checks={(change.checks?.list ?? []).map(checkOf)}
          // The head the dock showed: a pull request that moved on since isn't merged unseen.
          onAccept={() => void model.merge(task.taskId, change.head ?? '', change.url)}
          {...(change.canBypassQueue === true
            ? { onBypassQueue: () => void model.merge(task.taskId, change.head ?? '', change.url, true) }
            : {})}
          onSendBack={(note) => void model.sendBack(task, note)}
          // What the lead committed since, up to the head the dock showed: pushed first, as the person says.
          // Going up on their own as the lead's turn ends, where the project's rules say so, they aren't the person's (ADR-072),
          // and nothing is accepted until they're on it. Held for Ship, they are neither: Ship sends them.
          unpushed={change.localHead === null || !personPushes(change) ? 0 : change.unpushed}
          going={change.localHead === null || !goingUp(change) ? 0 : change.unpushed}
          onPush={() => void model.push(task.taskId, change.localHead ?? '', change.url)}
          pushing={model.pushing.has(task.taskId)}
          // Waiting for Ship, whatever kind it is: Ship, which reviews them first, never Accept without them.
          {...(task.held === undefined || task.kind === 'review'
            ? {}
            : { held: task.held.commits, onShip: () => void model.ship(task.taskId), shipping: model.shipping.has(task.taskId) })}
          onOpenFile={(path) => onChanges(task, path)}
          accepting={model.merging.has(task.taskId)}
          // Pressed here or anywhere in the window: Merging at once, then In the queue as the runtime reads it, never Accept again.
          standing={mergeStandingOf(
            change,
            model.merging.has(task.taskId) || pressed.has(change.url),
            pressed.get(change.url) === 'bypass',
            pressed.get(change.url) === 'queue' || model.queuing.has(task.taskId),
          )}
          sendingBack={model.sending.has(task.taskId)}
          {...(model.error === null ? {} : { error: model.error })}
          text={{ number: (n: number) => `${change.prefix}${n}` }}
        />
        <div className={s.actions}>
          {/* Another of its repositories, whose last pull request merged with commits after it, opens a new one. */}
          {task.unshipped != null && (
            <ActionButton icon="pr" disabled={model.opening.has(task.taskId)} onClick={() => void model.openChange(task.taskId)}>
              {text.openNewChange}
            </ActionButton>
          )}
          {/* A repository of the task that ended on its branch merges here, beside the pull request of the rest. */}
          {task.here.length > 0 && (
            <ActionButton icon="branch" disabled={model.merging.has(task.taskId)} onClick={() => void model.mergeHere(task)}>
              {mergeHereLabel(task.here, true)}
            </ActionButton>
          )}
          <ActionButton icon="arrow" onClick={() => onTask(task.threadId)}>
            {text.openTask}
          </ActionButton>
        </div>
      </Dock>
    )
  }

  const waiting =
    task.phase === 'held'
      ? boardText.held
      : task.phase === 'planned' && task.plan?.startsAt != null
        ? boardText.startsIn(Math.ceil((new Date(task.plan.startsAt).getTime() - new Date(now).getTime()) / 1000))
        : null
  return (
    <Dock label={label} name={waitsUpNext(task) ? text.phase.planned : text.phase[task.phase]} sub={sub} onClose={onClose}>
      <WorkPeek
        title={task.title}
        {...(waiting !== null
          ? { note: waiting }
          : task.externalWait !== undefined
            ? { note: externalWaitWords(task.externalWait, clock) }
            : task.queued !== null
              ? { note: queuedWords(task.queued) }
              : task.waits !== null
                ? { note: waitsWords(name(task.waits.agentId), clock(task.waits.until), task.step, task.waits.left) }
                : task.reconnects != null
                  ? { note: reconnectsWords(task.reconnects, clock) }
                  : task.summary === null
                    ? {}
                    : { note: task.summary.split('\n')[0] ?? '' })}
        status={
          task.phase === 'waiting'
            ? TaskStatus.Yours
            : task.queued !== null
              ? TaskStatus.Queued
              : task.waits !== null || task.reconnects != null
                ? TaskStatus.Paused
                : task.phase === 'stopped'
                  ? TaskStatus.Stopped
                  : task.phase === 'running'
                    ? TaskStatus.Running
                    : TaskStatus.Done
        }
        steps={stepsOf(task)}
        lead={lead}
      />
      {model.error !== null && <Problem className={s.failure}>{model.error}</Problem>}
      <div className={s.actions}>
        {task.phase === 'ready' && task.nothingBuilt !== true && (
          <ActionButton icon="file" onClick={() => onChanges(task)}>
            {text.review}
          </ActionButton>
        )}
        {/* Work that ended on its branch merges here, or can still open its pull request, as the person says. */}
        {task.phase === 'ready' && task.nothingBuilt !== true && change === null && task.here.length > 0 && (
          <ActionButton icon="branch" disabled={model.merging.has(task.taskId)} onClick={() => void model.mergeHere(task)}>
            {mergeHereLabel(task.here)}
          </ActionButton>
        )}
        {task.phase === 'ready' && task.nothingBuilt !== true && change === null && (
          <ActionButton icon="pr" disabled={model.opening.has(task.taskId)} onClick={() => void model.openChange(task.taskId)}>
            {text.openChange}
          </ActionButton>
        )}
        {/* Its last pull request merged or closed, the commits after it go in a new one (ADR-034). */}
        {task.phase === 'ready' && change !== null && task.unshipped != null && (
          <ActionButton icon="pr" disabled={model.opening.has(task.taskId)} onClick={() => void model.openChange(task.taskId)}>
            {text.openNewChange}
          </ActionButton>
        )}
        <ActionButton icon="arrow" onClick={() => onTask(task.threadId)}>
          {text.openTask}
        </ActionButton>
      </div>
    </Dock>
  )
}
