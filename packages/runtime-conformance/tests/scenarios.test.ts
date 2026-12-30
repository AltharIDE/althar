import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { scenarios } from '../scenarios/index'
import { compare, owed, reference, report, run, servedOnly, underTest, within } from '../src/index'

/*
 * Every scenario against a pair of runtimes, two at once, and nothing they gave differs. Without a program named
 * (ALTHAR_RUNTIME_PROGRAM) the TypeScript runtime is held to itself: what it gives twice alike is what the other is held
 * to. ALTHAR_SCENARIO_TIMES runs each so many times, and ALTHAR_SCENARIOS_SERVED=1 only those whose calls the Rust
 * runtime serves (apps/runtime/owed.json): the others say it doesn't yet, and nothing of the two. One that starts on an
 * empty profile isn't among them either, as the Rust runtime opens only a profile a released Althar opened first.
 * ALTHAR_SCENARIOS_PART=2/3 runs the second of three parts of them, so several machines share them.
 */

const pair = [reference(), underTest()] as const
const times = Number(process.env.ALTHAR_SCENARIO_TIMES ?? 1)

const those = () => {
  if (!servedOnly()) return scenarios
  const missing = owed()
  const opens = scenarios.filter((scenario) => (scenario.seed ?? 'empty') !== 'empty')
  return opens.filter((scenario) => scenario.steps.every((step) => !('call' in step) || !missing.has(step.call)))
}

/** Every so-many-th scenario, so an area whose scenarios are long is shared among the parts. */
const part = () => {
  const said = process.env.ALTHAR_SCENARIOS_PART ?? '1/1'
  const [at = 0, of = 0] = said.split('/').map(Number)
  if (!(Number.isInteger(at) && Number.isInteger(of) && at >= 1 && at <= of))
    throw new Error(`ALTHAR_SCENARIOS_PART is a part of so many, as 2/3, not ${said}`)
  return those().filter((_, index) => index % of === at - 1)
}

describe(`${pair[0].name} and ${pair[1].name}`, () => {
  for (const scenario of part())
    for (let time = 1; time <= times; time++)
      it.live(times === 1 ? scenario.name : `${scenario.name} (${time} of ${times})`, () =>
        Effect.gen(function* () {
          const [one, other] = yield* Effect.all([run(scenario, pair[0]), run(scenario, pair[1])], { concurrency: 2 })
          const differences = within(scenario, compare(scenario.name, one, other))
          assert.strictEqual(report(scenario.name, one, other, differences), '')
        }),
      )
})
