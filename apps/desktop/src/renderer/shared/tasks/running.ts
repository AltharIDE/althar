import { words } from '@althar/words'
import { type BackgroundCommand, type Launch, workerNameOf, workerPreviewTarget } from '@althar/contracts'
import type { RunningProcess } from '@althar/ui/composer'
import type { RunCardProps } from '@althar/ui/thread'

import type { RunContent } from '../thread/thread'
import { ago, running } from '../words/time'

/*
 * What runs behind a conversation, as the Running pill over its composer
 * shows it: what an agent left running, and what Althar runs of the project
 * itself (ADR-022, ADR-023).
 */

/** A run on a worker from an older workspace, which doesn't say where it answers there: its link says this. */
export const PREVIEW = words.app.shared.running.preview

/**
 * Where one answers, as the pill says it: the address without its scheme or a bare trailing slash. A run on a worker
 * answers at an address of Althar's own that says nothing, so it says where it answers there: its port by the worker's
 * name, `hermes-box:5173`.
 */
export const addressOf = (url: string, shown?: string) =>
  workerPreviewTarget(url) === null ? url.replace(/^https?:\/\//, '').replace(/\/$/, '') : (shown ?? PREVIEW)

/** Where a run on one of the workspace's workers runs, by the worker's name. */
export const onOf = (workerId: string | undefined) => (workerId === undefined ? {} : { on: workerNameOf(workerId) })

/** What runs, each with how long it has run, or when it ended by itself and how; with `where`, where each runs. */
export const runningOf = (
  background: ReadonlyArray<
    BackgroundCommand & {
      readonly where?: string
      readonly branch?: string | null | undefined
      readonly workerId?: string | undefined
      readonly shown?: string | undefined
    }
  >,
  now: string,
  { where = false }: { readonly where?: boolean } = {},
): ReadonlyArray<RunningProcess> =>
  background.map((command) => ({
    id: command.id,
    command: command.command,
    ...(command.name === undefined || command.name === command.command ? {} : { name: command.name }),
    ...(command.label === undefined || command.label === command.command ? {} : { label: command.label }),
    ...(where && command.where !== undefined ? { where: command.where } : {}),
    // A branch's run names it on the pill, alone or among others.
    ...(command.branch == null ? {} : { branch: command.branch }),
    ...(command.url === null ? {} : { url: addressOf(command.url, command.shown) }),
    ...onOf(command.workerId),
    ...(command.ended === null
      ? { since: running(command.startedAt, now) }
      : { since: ago(command.ended.at, new Date(now)), exited: command.ended.code }),
  }))

/**
 * A run's card as the thread keeps it: where, the command, where it answers, and how it ended. In its own task's thread,
 * where the header names the task, where it runs isn't shown.
 */
export const runCardOf = (
  run: RunContent,
  threadTask: string | null = null,
): Pick<RunCardProps, 'where' | 'ownThread' | 'name' | 'command' | 'url' | 'ended'> => ({
  where: run.where,
  ...(run.taskId !== null && run.taskId === threadTask ? { ownThread: true } : {}),
  ...(run.name == null || run.name === run.command ? {} : { name: run.name }),
  command: run.command,
  ...(run.url === null ? {} : { url: addressOf(run.url, run.shown) }),
  ...(run.ended === null
    ? {}
    : { ended: { code: run.ended.code, stopped: run.ended.stopped, ...(run.ended.last === null ? {} : { last: run.ended.last }) } }),
})

/** Marks a run's row among a lead's in the pill, so the two never share an id. */
const RUN = 'run:'

/** The id of the Althar run a pill row stands for, or null for one its lead left running. */
export const runIdOf = (rowId: string): string | null => (rowId.startsWith(RUN) ? rowId.slice(RUN.length) : null)

/**
 * What the pill over a composer lists: what the lead left running, then the runs under way (ADR-090, reversed in
 * ADR-096). They are separate processes with no shared identity, so a run is never taken for a lead's row because
 * the two say one address; each keeps its own row and its own Stop. A run's output is its card's.
 */
export const pillOf = (
  left: ReadonlyArray<BackgroundCommand & { readonly where?: string }>,
  launches: ReadonlyArray<Launch>,
  now: string,
  { where = false }: { readonly where?: boolean } = {},
): ReadonlyArray<RunningProcess> => [
  ...runningOf(left, now, { where }),
  ...runningOf(
    launches.filter((launch) => launch.ended === null).map((launch) => ({ ...launch, id: `${RUN}${launch.id}` })),
    now,
    { where },
  ).map((row) => ({ ...row, output: false })),
]
