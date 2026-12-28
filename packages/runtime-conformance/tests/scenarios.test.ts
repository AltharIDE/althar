import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { scenarios } from '../scenarios/index'
import { compare, reference, report, run, underTest } from '../src/index'

/*
 * Every scenario against a pair of runtimes, two at once, and nothing they gave differs. Without a program named
 * (ALTHAR_RUNTIME_PROGRAM) the TypeScript runtime is held to itself: what it gives twice alike is what the other is held
 * to. ALTHAR_SCENARIO_TIMES runs each so many times.
 */

const pair = [reference(), underTest()] as const
const times = Number(process.env.ALTHAR_SCENARIO_TIMES ?? 1)

describe(`${pair[0].name} and ${pair[1].name}`, () => {
  for (const scenario of scenarios)
    for (let time = 1; time <= times; time++)
      it.live(times === 1 ? scenario.name : `${scenario.name} (${time} of ${times})`, () =>
        Effect.gen(function* () {
          const [one, other] = yield* Effect.all([run(scenario, pair[0]), run(scenario, pair[1])], { concurrency: 2 })
          const differences = compare(scenario.name, one, other)
          assert.strictEqual(report(scenario.name, one, other, differences), '')
        }),
      )
})
