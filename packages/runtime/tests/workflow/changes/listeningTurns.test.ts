import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Queue } from 'effect'
import { TestClock } from 'effect/testing'

import { Background, backgroundLayer } from '../../../src/kit/background/background'
import { inTurns } from '../../../src/workflow/changes/listening'

/* When pull requests are listened to (workflow/changes/listening.ts): all of them in turns, and one sooner as its task asks. */

describe('listening in turns', () => {
  it.effect('asks about everything each turn, though tasks ask for theirs one after another', () =>
    Effect.gen(function* () {
      const wake = yield* Queue.sliding<string | null>(16)
      const asked: Array<string | null> = []
      const background = yield* Background
      yield* background.run('Changes.listen', (loop) =>
        inTurns(loop, wake, Duration.seconds(30), (only) => Effect.sync(() => void asked.push(only))),
      )
      yield* TestClock.adjust(Duration.seconds(1))
      // A task opened every ten seconds, for a minute and a half.
      for (let n = 0; n < 9; n++) {
        Queue.offerUnsafe(wake, `task_${n}`)
        yield* TestClock.adjust(Duration.seconds(10))
      }
      assert.deepStrictEqual(
        asked.filter((only) => only !== null),
        Array.from({ length: 9 }, (_, n) => `task_${n}`),
      )
      assert.lengthOf(
        asked.filter((only) => only === null),
        3,
      )
      // Asked about everything now, the next turn is a whole one on.
      Queue.offerUnsafe(wake, null)
      yield* TestClock.adjust(Duration.seconds(29))
      assert.lengthOf(
        asked.filter((only) => only === null),
        4,
      )
      yield* TestClock.adjust(Duration.seconds(1))
      assert.lengthOf(
        asked.filter((only) => only === null),
        5,
      )
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )
})
