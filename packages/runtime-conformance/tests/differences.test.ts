import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { tasks } from '../scenarios/tasks'
import { compare, type Ran, reference, report, run, type Scenario, underTest } from '../src/index'

/* A difference is found where it is, and nowhere else: two runs alike, then one of them with one thing in it changed. */

const scenario = tasks[0]!

const placesOf = (one: Ran, other: Ran) => compare(scenario.name, one, other, []).map((difference) => difference.at)

/** The run with one table's rows through `change`. */
const withRows = (ran: Ran, table: string, change: (rows: Ran['tables'][string]['rows']) => Ran['tables'][string]['rows']): Ran => {
  const kept = ran.tables[table]!
  return { ...ran, tables: { ...ran.tables, [table]: { ...kept, rows: change(kept.rows) } } }
}

/** The run with a receipt of asking `operation` outside Althar, made before the rest of the record. */
const withReceipt = (ran: Ran, operation: string): Ran => {
  const made = (table: string, row: Ran['tables'][string]['rows'][number]) => (one: Ran) => withRows(one, table, (rows) => [row, ...rows])
  const later = withRows(ran, 'record_events', (rows) => rows.map((row) => ({ ...row, sequence: Number(row.sequence) + 1 })))
  const [change] = ran.tables.change_log!.rows
  const [event] = ran.tables.record_events!.rows
  return [
    made('mutation_receipts', { id: 'rcpt_x', work_item_id: 'work_x', operation }),
    made('work_items', { id: 'work_x' }),
    made('change_log', { ...change!, cursor: 0, aggregate_id: 'rcpt_x' }),
    made('record_events', { ...event!, sequence: 1, aggregate_id: 'rcpt_x' }),
  ].reduce<Ran>((one, make) => make(one), {
    ...later,
    settles: ran.settles.map((settle) => ({ ...settle, sequence: settle.sequence + 1 })),
  })
}

describe('two runs compared', () => {
  it.live('says where one answer, one row or one prompt differs, and nothing where none does', () =>
    Effect.gen(function* () {
      const [one, other] = yield* Effect.all([run(scenario, reference()), run(scenario, underTest())], { concurrency: 2 })
      assert.deepStrictEqual(placesOf(one, other), [])

      const answered: Ran = {
        ...other,
        steps: other.steps.map((step) =>
          step.step.endsWith('GetFileDiff')
            ? { ...step, given: JSON.parse(JSON.stringify(step.given).replace('"add":1', '"add":2')) as Ran['steps'][number]['given'] }
            : step,
        ),
      }
      assert.deepStrictEqual(placesOf(one, answered), ['answers › 7 GetFileDiff.answer.file.add'])
      assert.strictEqual(
        report(scenario.name, one, answered, compare(scenario.name, one, answered, [])),
        `${scenario.name}: ${one.program} and ${other.program} differ in 1 place\n  answers › 7 GetFileDiff.answer.file.add\n    - 1\n    + 2`,
      )

      const written = withRows(other, 'tasks', (rows) => rows.map((row) => ({ ...row, title: 'Add a note' })))
      assert.deepStrictEqual(placesOf(one, written), ['database › tasks › task#1 › title'])
      const lost = withRows(other, 'threads', (rows) => rows.slice(1))
      assert.strictEqual(placesOf(one, lost).length, 1)
      assert.match(placesOf(one, lost)[0] ?? '', /^database › threads › thr#\d+$/)
      const spaced = withRows(other, 'thread_items', (rows) =>
        rows.map((row, at) => (at === 0 ? { ...row, content: JSON.stringify(JSON.parse(String(row.content)), null, 1) } : row)),
      )
      assert.strictEqual(placesOf(one, spaced).length, 1)
      assert.match(placesOf(one, spaced)[0] ?? '', /› content \(the same value, written otherwise\)$/)

      const [first, ...rest] = other.agents.prompts
      const prompted: Ran = { ...other, agents: { ...other.agents, prompts: [`${first} And mind the tests.`, ...rest] } }
      assert.strictEqual(placesOf(one, prompted).length, 1)
      assert.match(placesOf(one, prompted)[0] ?? '', /^agents › prompts\.\d$/)

      // Let be where it is accepted, by its place, in that scenario alone.
      const at = 'database › tasks › * › title'
      assert.deepStrictEqual(compare(scenario.name, one, written, [{ at, scenario: scenario.name, reason: 'Said here.' }]), [])
      assert.strictEqual(compare(scenario.name, one, written, [{ at, scenario: 'another', reason: 'Said there.' }]).length, 1)

      // Receipts of what one asked outside Althar and the other doesn't keep, with their work items and what the record says of
      // them, are let be by what was asked; one of anything else is a difference still.
      const asked = withReceipt(other, 'rerun_check')
      assert.isAbove(placesOf(one, asked).length, 0)
      const letBe = [{ receipts: 'rerun_check', reason: 'Said here.' }]
      assert.deepStrictEqual(compare(scenario.name, one, asked, letBe), [])
      assert.isAbove(compare(scenario.name, one, withReceipt(other, 'open_change'), letBe).length, 0)

      // And what one observes for itself, by its kind.
      const seen = withRows(other, 'observations', (rows) => [...rows, { id: 'obs_x', subject_type: 'merge_line', kind: 'gone' }])
      assert.isAbove(placesOf(one, seen).length, 0)
      assert.deepStrictEqual(compare(scenario.name, one, seen, [{ observed: 'merge_line.gone', reason: 'Said here.' }]), [])
      assert.isAbove(compare(scenario.name, one, seen, [{ observed: 'merge_line.landed', reason: 'Said here.' }]).length, 0)

      // And that one is done with a kind of follow-up, which is there all the same.
      const owing = withRows(other, 'work_items', (rows) =>
        rows.map((row) => (row.kind === 'turn_ended' ? { ...row, state: 'claimed', lease_expires_at: 'later' } : row)),
      )
      assert.isAbove(placesOf(one, owing).length, 0)
      const owed = [{ owed: 'turn_ended', reason: 'Said here.' }]
      assert.deepStrictEqual(compare(scenario.name, one, owing, owed), [])
      const without = withRows(other, 'work_items', (rows) => rows.filter((row) => row.kind !== 'turn_ended'))
      assert.isAbove(compare(scenario.name, one, without, owed).length, 0)
    }),
  )

  it.live('finds a task titled otherwise in what a runtime answers, feeds, prompts and keeps', () =>
    Effect.gen(function* () {
      const retitled = JSON.parse(JSON.stringify(scenario).replace('"title":"Add notes"', '"title":"Add memos"')) as Scenario
      const [one, other] = yield* Effect.all([run(scenario, reference()), run(retitled, underTest())], { concurrency: 2 })
      const places = placesOf(one, other)
      for (const part of [
        'answers › 2 StartTask.answer.title',
        'feed › 2 StartTask',
        'agents › prompts',
        'database › tasks › task#1 › title',
      ])
        assert.isTrue(
          places.some((place) => place.startsWith(part)),
          `${part} among\n${places.join('\n')}`,
        )
    }),
  )
})
