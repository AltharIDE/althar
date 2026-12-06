import { Ledger } from '@althar/persistence-sqlite'
import { Cause, Effect, Layer } from 'effect'

import { Background } from '../../kit/background/background'

/*
 * The feed's history from before each change carried its task and thread (docs/plans/refactor.md, 2.4): the ledger
 * writes both as it adds a change, and 0112 left the changes a store had before it to fill here, in the background, a
 * batch at a time from the newest down (`Ledger.fillHistory`), so a launch never waits for it. Until a change is
 * filled, what reads it works its task and thread out as it always did (`taskOfChange`, `threadOfChange`), so the
 * feed and the cards read the same before, during and after. Once none is left, the loop ends, and on every launch
 * after, its first round finds none.
 */

/**
 * The changes a round fills. Each round holds the writer, on the runtime's thread, for as long as it takes: 2,000 took
 * 13 to 25 ms on a loaded computer, a pause a press could meet, so 500 keep each to a few milliseconds.
 */
const BATCH = 500

export const fillFeedHistory = Layer.effectDiscard(
  Effect.gen(function* () {
    const ledger = yield* Ledger
    const round = ledger.fillHistory(BATCH).pipe(
      Effect.map((more) => (more ? ('more' as const) : ('done' as const))),
      Effect.catchCause((cause) =>
        Cause.hasInterruptsOnly(cause)
          ? Effect.interrupt
          : Effect.as(Effect.logWarning('Could not fill the task and thread of the feed’s history', cause), 'failed' as const),
      ),
    )
    yield* (yield* Background).run('Feed.history', (loop) =>
      Effect.gen(function* () {
        // A launch's own work first.
        yield* loop.sleep('10 seconds')
        for (;;) {
          const did = yield* loop.round(round)
          if (did === 'done') return
          // Between batches, the writer is the rest of the runtime's; after a failure, for a while.
          yield* loop.sleep(did === 'more' ? '100 millis' : '1 minute')
        }
      }),
    )
  }),
)
