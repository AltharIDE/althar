import { Effect, Queue } from 'effect'

import type { Running } from '../state'

/**
 * A thread's task moving between the workspace and a worker, as its turns see it: held while it moves, so no turn starts in the
 * folder the move brings back and closes, and marked moved once it has, so its next turn starts afresh where it is now.
 */
export const makeThreadMoves = (threads: ReadonlyMap<string, Running>) => ({
  moved: (threadId: string, lead?: { readonly model?: string; readonly effort?: string }) =>
    Effect.sync(() => {
      const running = threads.get(threadId)
      if (running === undefined) return
      running.moved = true
      // A model picked for where it went is the fresh session's: a pick for its next turn here goes with it.
      if (lead !== undefined) {
        running.movedLead = lead
        if (running.nextLead?.agentId === running.entry.definition.id) running.nextLead = undefined
      }
    }),
  // Read and held in one step, with nothing between: a turn that begins after this sees the hold at its dispatch, and one
  // being delivered already (its lead taken up, `leadHeld`, its prompt not out yet) counts as under way, so the two never
  // run together.
  holdForMove: (threadId: string) =>
    Effect.sync(() => {
      const running = threads.get(threadId)
      if (running === undefined) return 'none' as const
      if (running.turnRunning || running.leadHeld) return 'turn' as const
      running.moving = true
      return 'held' as const
    }),
  moveDone: (threadId: string) =>
    Effect.suspend(() => {
      const running = threads.get(threadId)
      if (running === undefined || running.moving !== true) return Effect.void
      running.moving = false
      return Queue.offer(running.wake, undefined).pipe(Effect.asVoid)
    }),
})
