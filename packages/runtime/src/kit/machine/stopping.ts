import { Clock, Duration, Effect } from 'effect'

import { type Listed, listProcesses } from './machine'
import { holding, treeOf } from './ports'

/*
 * How Althar stops processes it doesn't run itself: what its agents left
 * running in the background, and what settled work left (workflow/tasks/leftBehind.ts).
 * Claude Code runs a background command in a shell that leads a process
 * group of its own; stopping the command ends that shell, and what the shell
 * started, a dev server, Storybook or `vp preview`, runs on under launchd in
 * the shell's old group. So a command is stopped with everything it started,
 * found while its shell still holds the file its output goes to: each
 * process, and the group it leads, asked to stop, then killed, and only while
 * it is still the one that was listed. Not on Windows, which has no groups
 * and where `lsof` can't say.
 */

/** A process as it was seen: its pid, and when it started, where the listing said, as a later process given its pid is none of what is stopped. */
export interface Seen {
  readonly pid: number
  readonly started?: number
}

/** Processes as a listing has them. */
export const seenIn = (listing: ReadonlyMap<number, Listed> | null, pids: Iterable<number>): ReadonlyArray<Seen> =>
  [...pids].map((pid) => {
    const started = listing?.get(pid)?.started
    return started === undefined ? { pid } : { pid, started }
  })

/** How long a process asked to stop has before it is killed, and how long a kill is given. */
const GRACE = Duration.seconds(3)
const KILLED = Duration.seconds(1)

/** Whether a process runs, or the group it led does: a shell's group outlives it. */
const alive = (pid: number) =>
  [pid, -pid].some((target) => {
    try {
      process.kill(target, 0)
      return true
    } catch {
      return false
    }
  })

/** Sends a process, and the group it leads where it leads one, a signal; one gone already is fine. */
const signal = (pid: number, sent: 'SIGTERM' | 'SIGKILL') => {
  for (const target of [-pid, pid])
    try {
      process.kill(target, sent)
    } catch {
      // Gone already, or no group of its own.
    }
}

/**
 * Those whose pid is still their own, asked just before each signal. One that has gone keeps its group's, which no later
 * process is given while any of the group runs.
 */
const stillThemselves = (seen: ReadonlyArray<Seen>) =>
  Effect.gen(function* () {
    if (seen.every((one) => one.started === undefined)) return seen
    const listing = yield* listProcesses()
    return seen.filter((one) => {
      const now = listing?.get(one.pid)?.started
      return one.started === undefined || now === undefined || now === one.started
    })
  })

/** Waits for each to end, up to `limit`; those still running. */
const survivorsOf = (seen: ReadonlyArray<Seen>, limit: Duration.Duration) =>
  Effect.gen(function* () {
    const until = (yield* Clock.currentTimeMillis) + Duration.toMillis(limit)
    let left = seen.filter((one) => alive(one.pid))
    while (left.length > 0 && (yield* Clock.currentTimeMillis) < until) {
      yield* Effect.sleep(Duration.millis(50))
      left = left.filter((one) => alive(one.pid))
    }
    return left.length === 0 ? left : yield* stillThemselves(left)
  })

/**
 * Stops processes: each, and its group, asked to stop (TERM), then those
 * still running killed once `grace` is up. Those that outlived that.
 */
export const stopProcesses = (seen: ReadonlyArray<Seen>, grace: Duration.Duration = GRACE) =>
  Effect.gen(function* () {
    if (seen.length === 0) return []
    const own = yield* stillThemselves(seen)
    for (const one of own) signal(one.pid, 'SIGTERM')
    const asked = yield* survivorsOf(own, grace)
    for (const one of asked) signal(one.pid, 'SIGKILL')
    return (yield* survivorsOf(asked, KILLED)).map((one) => one.pid)
  })

/**
 * What a background command runs as, while it runs: the processes holding
 * the file its output goes to, with everything they started. Only what
 * `agent` started, never the agent itself, which reads that file too, nor
 * Althar; with no agent process, as in tests, what Althar started. Empty
 * where nothing else holds it, as the command has gone; null where that can't
 * be told, as there is no such file (Codex), or something `agent` didn't start
 * holds it.
 */
export const treeOfCommand = (outputPath: string | null, agent: number | undefined): Effect.Effect<ReadonlyArray<Seen> | null> =>
  Effect.gen(function* () {
    if (outputPath === null) return null
    const held = (yield* holding(outputPath))?.filter((pid) => pid !== agent && pid !== process.pid)
    if (held === undefined) return null
    if (held.length === 0) return []
    const listing = yield* listProcesses()
    if (listing === null) return null
    const parents = new Map([...listing].map(([pid, one]) => [pid, one.parent]))
    const below = treeOf(parents, [agent ?? process.pid])
    const tree = treeOf(
      parents,
      held.filter((pid) => below.has(pid)),
    )
    return tree.size === 0 ? null : seenIn(listing, tree)
  })
