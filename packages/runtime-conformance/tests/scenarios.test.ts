import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { scenarios } from '../scenarios/index'
import { compare, reference, report, run, underTest } from '../src/index'

/*
 * Every scenario against a pair of runtimes, two at once, and nothing they gave differs. Without a program named
 * (ALTHAR_RUNTIME_PROGRAM) the TypeScript runtime is held to itself: what it gives twice alike is what the other is held
 * to. ALTHAR_SCENARIO_TIMES runs each so many times, and ALTHAR_SCENARIOS_SERVED=1 only those whose calls the Rust
 * runtime serves (apps/runtime/owed.json): the others say it doesn't yet, and nothing of the two.
 */

const pair = [reference(), underTest()] as const
const times = Number(process.env.ALTHAR_SCENARIO_TIMES ?? 1)

const owed = () => {
  const file = join(import.meta.dirname, '../../../apps/runtime/owed.json')
  return new Set((JSON.parse(readFileSync(file, 'utf8')) as { readonly calls: ReadonlyArray<string> }).calls)
}

const those = () => {
  if (process.env.ALTHAR_SCENARIOS_SERVED !== '1') return scenarios
  const missing = owed()
  return scenarios.filter((scenario) => scenario.steps.every((step) => !('call' in step) || !missing.has(step.call)))
}

describe(`${pair[0].name} and ${pair[1].name}`, () => {
  for (const scenario of those())
    for (let time = 1; time <= times; time++)
      it.live(times === 1 ? scenario.name : `${scenario.name} (${time} of ${times})`, () =>
        Effect.gen(function* () {
          const [one, other] = yield* Effect.all([run(scenario, pair[0]), run(scenario, pair[1])], { concurrency: 2 })
          const differences = compare(scenario.name, one, other)
          assert.strictEqual(report(scenario.name, one, other, differences), '')
        }),
      )
})
