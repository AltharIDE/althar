import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { scenarios } from '../scenarios/index'
import {
  accepted,
  type Scenario,
  compare,
  comparesFeed,
  owed,
  reference,
  report,
  run,
  servedOnly,
  underTest,
  within,
  withoutLooks,
} from '../src/index'

/*
 * Every scenario against a pair of runtimes, two at once, and nothing they gave differs. Without a program named
 * (ALTHAR_RUNTIME_PROGRAM) the TypeScript runtime is held to itself: what it gives twice alike is what the other is held
 * to. ALTHAR_SCENARIO_TIMES runs each so many times, and ALTHAR_SCENARIOS_SERVED=1 only those whose calls the Rust
 * runtime serves (apps/runtime/owed.json): the others, and one that says what it owes, say it doesn't yet, and nothing of the two.
 * ALTHAR_SCENARIOS_PART=2/3 runs the second of three parts of them, so several machines share them, and with
 * ALTHAR_SCENARIOS_EACH_STEP=1 those that between them reach the whole harness as well (`firstOfEach`).
 */

const pair = [reference(), underTest()] as const
const times = Number(process.env.ALTHAR_SCENARIO_TIMES ?? 1)

const those = () => {
  if (!servedOnly()) return scenarios
  const missing = owed()
  return scenarios.filter(
    (scenario) => scenario.owes === undefined && scenario.steps.every((step) => !('call' in step) || !missing.has(step.call)),
  )
}

/** Every so-many-th scenario, so an area whose scenarios are long is shared among the parts. */
const part = () => {
  const said = process.env.ALTHAR_SCENARIOS_PART ?? '1/1'
  const [at = 0, of = 0] = said.split('/').map(Number)
  if (!(Number.isInteger(at) && Number.isInteger(of) && at >= 1 && at <= of))
    throw new Error(`ALTHAR_SCENARIOS_PART is a part of so many, as 2/3, not ${said}`)
  const ours = those()
  const firsts = process.env.ALTHAR_SCENARIOS_EACH_STEP === '1' ? firstOfEach(ours) : new Set()
  return ours.filter((scenario, index) => index % of === at - 1 || firsts.has(scenario))
}

/** What of a call the harness acts on itself, rather than what is asked. */
const ASKING = ['approval', 'by', 'over', 'unanswered', 'until'] as const

/** What a step is, by what it is given: a call is one kind, whichever it is, but for how it is asked, one not waited for by its name as a stream goes another way, and a knock with a proof another than one without. */
const kindsOf = (step: Scenario['steps'][number]): ReadonlyArray<string> =>
  'call' in step
    ? ['call', ...ASKING.filter((name) => name in step), ...('unanswered' in step ? [`${step.call} unanswered`] : [])]
    : Object.entries(step).flatMap(([name, given]) =>
        typeof given === 'object' && given !== null
          ? (Array.isArray(given) ? given : [given]).flatMap((one: unknown) =>
              typeof one === 'object' && one !== null ? Object.keys(one).map((key) => `${name}.${key}`) : [name],
            )
          : [name, ...(name === 'does' ? [`does ${String(given)}`] : [])],
      )

/** The first scenario to take each kind of step, to say each thing of itself, and to start from each profile; and each a worker does its work in, as what it does is the harness's. */
const firstOfEach = (ours: ReadonlyArray<Scenario>): ReadonlySet<unknown> => {
  const firsts = new Map<string, Scenario>()
  for (const scenario of ours)
    for (const kind of [
      `seed ${scenario.seed ?? ''}`,
      ...Object.keys(scenario).map((name) => `scenario.${name}`),
      // What is done by hand isn't settled where the step after it waits for what comes of it.
      ...(scenario.steps.some((step, at) => 'byHand' in step && 'until' in (scenario.steps[at + 1] ?? {})) ? ['byHand, waited for'] : []),
      ...scenario.steps.flatMap(kindsOf),
    ])
      if (!firsts.has(kind)) firsts.set(kind, scenario)
  return new Set([...firsts.values(), ...ours.filter(({ steps }) => steps.some((step) => 'worker' in step))])
}

describe(`${pair[0].name} and ${pair[1].name}`, () => {
  for (const scenario of part())
    for (let time = 1; time <= times; time++)
      it.live(times === 1 ? scenario.name : `${scenario.name} (${time} of ${times})`, () =>
        Effect.gen(function* () {
          const ran = yield* Effect.all([run(scenario, pair[0]), run(scenario, pair[1])], { concurrency: 2 })
          const [one, other] = scenario.looksInOwnTime === true ? [withoutLooks(ran[0]), withoutLooks(ran[1])] : ran
          const differences = within(scenario, compare(scenario.name, one, other, accepted(), comparesFeed(scenario)))
          assert.strictEqual(report(scenario.name, one, other, differences), '')
        }),
      )
})
