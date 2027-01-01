import { join, resolve } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { afterEach, vi } from 'vite-plus/test'

import { compare, comparesFeed, type Ran, reference, report, run, type Scenario, typescript, underTest, within } from '../src/index'
import { alike, isApart } from '../src/compare/normalize'
import { idsIn, placesIn, readTables } from '../src/scenario/tables'

/* What two runs may differ in and still be alike, each rule on runs made by hand; and what a scenario says of itself. */

const hex = (one: number) => one.toString(16).padStart(32, '0')

const made = (changed: Partial<Ran> = {}): Ran => ({
  program: 'one',
  root: '/run/one',
  known: new Set(),
  steps: [],
  agents: { prompts: [], sessions: [], tools: {}, given: [], answered: [] },
  tables: {},
  disk: {},
  settles: [],
  ...changed,
})

const rows = (name: string, key: ReadonlyArray<string>, ...held: ReadonlyArray<Record<string, unknown>>) =>
  made({ tables: { [name]: { key, rows: held } } })

const differing = (one: Ran, other: Ran) => compare('a scenario', one, other, []).map((difference) => difference.at)

const change = (cursor: number, type: string, id: number, more: Record<string, unknown> = {}) => ({
  cursor,
  aggregate_type: type,
  aggregate_id: `${type}_${hex(id)}`,
  ...more,
})

/** A store's feed and record: its changes in order, the command of those that name one, and where each settle found it. */
const feed = (
  changes: ReadonlyArray<ReturnType<typeof change>>,
  causes: Readonly<Record<number, number>> = {},
  settles: ReadonlyArray<number> = [100],
): Ran => {
  const table = (held: ReadonlyArray<Record<string, unknown>>) => ({ key: ['cursor'], rows: held })
  return made({
    settles: settles.map((at) => ({ cursor: at, sequence: at })),
    tables: {
      change_log: table(changes),
      change_log_of: table(changes.map(({ cursor }) => ({ cursor, task_id: null }))),
      change_log_causes: table(
        Object.entries(causes).map(([cursor, command]) => ({ cursor: Number(cursor), command_id: `cmd_${hex(command)}` })),
      ),
      change_log_places: table(changes.map(({ cursor }) => ({ cursor, log: '' }))),
      record_events: { key: ['sequence'], rows: [] },
    },
  })
}

describe('what two runs may differ in', () => {
  it('is an id, a folder, a port and a token of its own, not which of them something names', () => {
    const answered = (root: string, ids: ReadonlyArray<number>, port: number, disk: number) =>
      made({
        root,
        steps: [
          {
            step: '1 GetBoard',
            given: {
              answer: {
                ids: ids.map((id) => `task_${hex(id)}`),
                at: `${root}/tmp/althar-models-${root === '/run/a' ? 'aB3xYz' : 'Qq12Zz'}`,
                disk,
              },
            },
            feed: [],
          },
        ],
        agents: { ...made().agents, prompts: [`http://127.0.0.1:${port}/mcp ${hex(port)}`] },
      })
    const one = answered('/run/a', [1, 2, 1], 4001, 10)
    assert.deepStrictEqual(differing(one, answered('/run/b', [8, 9, 8], 4002, 11)), [])
    assert.deepStrictEqual(differing(one, answered('/run/b', [8, 9, 9], 4002, 11)), ['answers › 1 GetBoard.answer.ids.2'])
  })

  it('is what a column that varies holds, where it is of its form', () => {
    const held = (pid: unknown) => rows('runtime_instances', ['id'], { id: 1, pid })
    assert.deepStrictEqual(differing(held(12), held(13)), [])
    assert.deepStrictEqual(differing(held(12), held('none')), ['database › runtime_instances › 1 › pid'])
    // The finder's rows are told apart by what they are of.
    const found = (id: number, title: string) => rows('finder_rows', ['id'], { id, source: 'said', source_id: 'a', title })
    assert.deepStrictEqual(differing(found(3, 'Kept'), found(5, 'Kept')), [])
    assert.deepStrictEqual(differing(found(3, 'Kept'), found(5, 'Lost')), ['database › finder_rows › said, a › title'])
  })

  it('is how much a place takes on the disk, not that it takes nothing', () => {
    const size = (bytes: number) => alike({ state: 'done', bytes, approximate: false }, (text) => text, isApart)
    assert.deepStrictEqual(size(4096), size(8192))
    assert.notDeepEqual(size(0), size(4096))
  })

  it('isn’t a table, a row more of one with no key, nor text that only looks like JSON', () => {
    assert.deepStrictEqual(differing(rows('notes', ['id']), made()), ['database › notes'])
    assert.deepStrictEqual(differing(rows('notes', [], { a: 1 }), rows('notes', [], { a: 1 }, { a: 2 })), ['database › notes › (2)'])
    assert.deepStrictEqual(differing(rows('notes', ['id'], { id: 1, body: '{one' }), rows('notes', ['id'], { id: 1, body: '{two' })), [
      'database › notes › 1 › body',
    ])
    const blob = (byte: number) => rows('notes', ['id'], { id: 1, body: new Uint8Array([byte]) })
    assert.deepStrictEqual(differing(blob(1), blob(1)), [])
    assert.deepStrictEqual(differing(blob(1), blob(2)), ['database › notes › 1 › body'])
  })

  it('is where cards moved among a log’s changes, not which cards', () => {
    const [task, item, card] = [change(1, 'task', 1), change(2, 'item', 2), change(3, 'card', 3)]
    const one = feed([task, item, card])
    assert.deepStrictEqual(differing(one, feed([task, { ...card, cursor: 2 }, { ...item, cursor: 3 }, { ...card, cursor: 4 }])), [])
    assert.deepStrictEqual(differing(one, feed([task, item])), ['database › change_log (cards) › , card#1'])
  })

  it('is which of two things wrote first between two settles, not what one of them went through, nor in which step', () => {
    const task = (cursor: number, state: string) => change(cursor, 'task', 1, { state })
    const item = (cursor: number) => change(cursor, 'item', 2)
    const one = feed([task(1, 'a'), task(2, 'b'), item(3)])
    assert.deepStrictEqual(differing(one, feed([task(1, 'a'), item(2), task(3, 'b')])), [])
    assert.isNotEmpty(differing(one, feed([task(1, 'b'), task(2, 'a'), item(3)])))
    assert.isNotEmpty(differing(feed([task(1, 'a'), item(2)], {}, [1, 2]), feed([item(1), task(2, 'a')], {}, [1, 2])))
    // What stopping wrote, past the last settle, is held so too.
    assert.deepStrictEqual(differing(feed([task(1, 'a'), item(2)], {}, [0]), feed([item(1), task(2, 'a')], {}, [0])), [])
  })

  it('is the order a change’s fields are written in, not what they hold', () => {
    const [task, item] = [
      { aggregateType: 'task', aggregateId: `task_${hex(1)}`, title: 'One' },
      { aggregateType: 'item', aggregateId: `item_${hex(2)}`, title: 'Two' },
    ]
    const heard = (...changes: ReadonlyArray<object>) =>
      made({ steps: [{ step: '1', given: { answer: null }, feed: changes.map((one) => ({ _tag: 'Changed', log: '', ...one })) }] })
    const turned = ({ aggregateType, aggregateId, title }: typeof task) =>
      aggregateType === 'task' ? { title, aggregateId, aggregateType } : { aggregateType, title, aggregateId }
    assert.deepStrictEqual(differing(heard(task, item), heard(turned(task), turned(item))), [])
    assert.isNotEmpty(differing(heard(task, item), heard(turned(task), { ...turned(item), title: 'Three' })))
  })

  it('is what a project sent before a change that comes with none says, as its client reads it again', () => {
    const projectId = `proj_${hex(1)}`
    const project = (running: number) => ({ objects: [{ kind: 'project', id: projectId, running }] })
    const heard = (...changes: ReadonlyArray<object>) =>
      made({
        steps: [
          {
            step: '1',
            given: { answer: null },
            feed: changes.map((one) => ({
              _tag: 'Changed',
              log: '',
              aggregateType: 'task',
              aggregateId: `task_${hex(2)}`,
              projectId,
              ...one,
            })),
          },
        ],
      })
    assert.deepStrictEqual(differing(heard(project(0), {}), heard(project(1), {})), [])
    assert.isNotEmpty(differing(heard({}, project(0)), heard({}, project(1))))
  })

  it('is when a feed that isn’t compared told of a thing, which names none of what the answers say', () => {
    const [one, two] = [`task_${hex(1)}`, `task_${hex(2)}`]
    const told = (...ids: ReadonlyArray<string>) =>
      made({
        steps: [
          {
            step: '1',
            given: { answer: null },
            feed: ids.map((id) => ({ _tag: 'Changed', log: '', aggregateType: 'task', aggregateId: id, projectId: null })),
          },
          { step: '2', given: { answer: [one, two] }, feed: [] },
        ],
      })
    // The first told of once more, as what it went through ended within the step.
    const pair = [told(one, two, one), told(one, two)] as const
    const compared = { compared: ['answers'] }
    const places = (feedNames: boolean) => within(compared, compare('a scenario', ...pair, [], feedNames)).map(({ at }) => at)
    assert.isFalse(comparesFeed(compared))
    assert.isTrue(comparesFeed({}))
    assert.isNotEmpty(places(true))
    assert.deepStrictEqual(places(comparesFeed(compared)), [])
  })

  it('is when a card moves next, said while agents were at work, not once they had come to rest', () => {
    const card = (turnsAt: string | null, during?: true) =>
      made({
        steps: [
          {
            step: '1',
            given: { answer: null },
            feed: [
              {
                _tag: 'Changed',
                log: '',
                aggregateType: 'card',
                aggregateId: `task_${hex(1)}`,
                objects: [{ kind: 'card', id: `task_${hex(1)}`, turnsAt }],
              },
            ],
            ...(during === undefined ? {} : { during }),
          },
        ],
      })
    assert.deepStrictEqual(differing(card(null, true), card('2026-12-01T09:00:30.000Z', true)), [])
    assert.isNotEmpty(differing(card(null), card('2026-12-01T09:00:30.000Z')))
  })

  it('is whether a turn’s changes name the command that started it, not whether the command’s own do', () => {
    const changes = [change(1, 'task', 1), change(2, 'turn_delivery', 2), change(3, 'item', 3)]
    const steps = [1, 2, 3]
    assert.deepStrictEqual(differing(feed(changes, { 1: 7, 2: 7 }, steps), feed(changes, { 1: 7 }, steps)), [])
    assert.deepStrictEqual(differing(feed(changes, { 1: 7 }, steps), feed(changes, {}, steps)), [
      'database › change_log › , 1 › command_id',
    ])
    // One given once the turn is under way is compared.
    assert.deepStrictEqual(differing(feed(changes, { 1: 7, 3: 8 }, steps), feed(changes, { 1: 7 }, steps)), [
      'database › change_log › , 3 › command_id',
    ])
  })

  it('is shown the first of where there are many, from where a long text parts', () => {
    const prompts = (word: string) => made({ agents: { ...made().agents, prompts: [`${'a'.repeat(500)} ${word} ${'b'.repeat(500)}`] } })
    const [part] = compare('a scenario', prompts('one'), prompts('two'), [])
    assert.match(part?.one ?? '', /^"…a+ one b+…"$/)
    const many = (from: number) => rows('notes', ['id'], ...Array.from({ length: 50 }, (_, id) => ({ id, n: id + from })))
    assert.match(report('many', many(0), many(1), compare('many', many(0), many(1), [])), /differ in 50 places[^]*\n {2}and 10 more$/)
  })
})

describe('a scenario', () => {
  afterEach(() => vi.unstubAllEnvs())

  it('is run against the programs named, a bundle on Node', () => {
    vi.stubEnv('ALTHAR_RUNTIME_PROGRAM', 'target/althar-runtime')
    vi.stubEnv('ALTHAR_RUNTIME_REFERENCE', 'other/runtime.js')
    assert.deepStrictEqual([underTest().command, underTest().args], [resolve('target/althar-runtime'), []])
    assert.strictEqual(reference().command, process.execPath)
    assert.strictEqual(reference().args.at(-1), resolve('other/runtime.js'))
  })

  it('reads a profile with no store as empty', () => {
    const nowhere = join(import.meta.dirname, 'nowhere')
    assert.deepStrictEqual([readTables(nowhere), idsIn(nowhere), placesIn(nowhere)], [{}, new Set(), { cursor: 0, sequence: 0 }])
  })

  it.live('fails where a call goes otherwise than it says, names what no step kept, or the runtime can’t start', () =>
    Effect.gen(function* () {
      const failing = (steps: Scenario['steps'], program = typescript()) =>
        run({ name: 'going wrong', steps }, program).pipe(
          Effect.sandbox,
          Effect.flip,
          Effect.map((cause) => String(cause)),
        )
      const missing = { call: 'GetThread', with: { threadId: `thr_${hex(1)}` } } as const
      assert.include(yield* failing([missing]), 'going wrong, step 1: GetThread was refused')
      assert.include(yield* failing([{ call: 'GetHome', refused: true }]), 'going wrong, step 1: GetHome was answered')
      // One its own client refuses, after a call that was answered: it isn't given that one's answer.
      const untaken = { call: 'SetCoAuthor', with: { on: 'no' as never } } as const
      assert.include(yield* failing([{ call: 'GetHome' }, untaken]), 'Schema validation failed')
      assert.include(yield* failing([{ call: 'GetBoard', with: { projectId: '$project' } }]), 'No step before kept $project')
      assert.include(yield* failing([{ do: 'tick', loop: 'Nothing' }]), 'No background work is named Nothing')
      assert.include(yield* failing([], { name: 'none', command: '/nowhere/runtime', args: [] }), 'none exited')
    }),
  )
})
