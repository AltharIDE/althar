import type { SessionEvent } from '@althar/provider-adapters'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { carryingOn, redirecting } from '../../../src/sessions/stalls/stalls'
import { type Finished, makeStallWatch, repeated, spanOf, type StallLimits } from '../../../src/sessions/stalls/stallWatch'
import type { LiveEvent } from '../../../src/store/instance/live'

/*
 * What the stall watch makes of what it is told, for the Rust to make the same of it
 * (apps/runtime/crates/sessions/tests/stall_watch.rs): each case is a story told to one watch, step by step, with what it
 * says to do after each.
 */

const FILE = new URL('../../../../../apps/runtime/crates/sessions/tests/vectors/stalls.json', import.meta.url)
const { kept, vector } = vectors(FILE)
afterAll(kept)

const LIMITS: StallLimits = {
  quiet: 600,
  quietInTool: 1_200,
  cancelGrace: 60,
  asleepAfter: 90,
  work: 6_000,
  turns: 5,
  busyShare: 0.05,
}

/** The CPU a turn's processes had used by `now`: from `base`, `per` a millisecond since `from`. */
interface Used {
  readonly from: number
  readonly base: number
  readonly per: number
}

/** A step of a story: something heard at a time, a look every 30 milliseconds over a time, or a step begun on the thread. */
type Step =
  | { readonly at: number; readonly hears: LiveEvent }
  | { readonly from: number; readonly to: number; readonly used?: Used }
  | { readonly at: number; readonly fresh: string }

const T = 't1'
const started = (turnId: string, byPerson = false): LiveEvent => ({ _tag: 'TurnStarted', threadId: T, turnId, byPerson })
const ended = (turnId: string, state = 'completed'): LiveEvent => ({ _tag: 'TurnEnded', threadId: T, turnId, state })
const agent = (event: SessionEvent): LiveEvent => ({ _tag: 'Agent', threadId: T, event })
const asks = (attentionId: string, threadId = T): LiveEvent => ({
  _tag: 'AttentionNeeded',
  threadId,
  attentionId,
  title: 'Which database?',
  reason: 'The agent asks.',
})
const answered = (attentionId: string): LiveEvent => ({ _tag: 'AttentionClosed', threadId: T, attentionId, outcome: 'answered' })
const over: LiveEvent = { _tag: 'SessionEnded', threadId: T, sessionId: 's1', state: 'completed' }
const command = (id: string, line: string | ReadonlyArray<string>): LiveEvent =>
  agent({
    _tag: 'ToolCall',
    toolCallId: id,
    title: 'Run it',
    kind: 'execute',
    status: 'in_progress',
    rawInput: { command: line },
  })
const done = (id: string, status: 'completed' | 'failed', output?: unknown): LiveEvent =>
  agent({ _tag: 'ToolCallUpdate', toolCallId: id, status, ...(output === undefined ? {} : { rawOutput: output }) })
const more = (id: string, said: object): LiveEvent => agent({ _tag: 'ToolCallUpdate', toolCallId: id, ...said } as SessionEvent)
const whole = (id: string, said: object): LiveEvent =>
  agent({ _tag: 'ToolCall', toolCallId: id, title: 'Edit board.ts', kind: 'edit', status: 'completed', ...said } as SessionEvent)
const failing = (id: string) => [command(id, 'npm test'), done(id, 'failed', { exitCode: 1, output: '1 failing' })]
const diff = (change: string, path = 'board.ts') => ({ _tag: 'Diff', path, created: false, change })

const hears = (at: number, ...events: ReadonlyArray<LiveEvent>): ReadonlyArray<Step> => events.map((event) => ({ at, hears: event }))
const looks = (from: number, to: number, used?: Used): Step => ({ from, to, ...(used === undefined ? {} : { used }) })

const story = (name: string, steps: ReadonlyArray<Step>, limits: Partial<StallLimits> = {}) =>
  it(name, () => {
    const held = { ...LIMITS, ...limits }
    const watch = makeStallWatch(held)
    const said = steps.map((step) => {
      if ('hears' in step) return watch.observe(step.hears, step.at)
      if ('fresh' in step) return (watch.fresh(step.fresh, step.at), [])
      const actions = []
      for (let now = step.from; now <= step.to; now += 30) {
        const { used } = step
        const cpu = used === undefined ? null : Math.floor(used.base + (now - used.from) * used.per)
        actions.push(...watch.look(now, () => cpu).map((action) => ({ now, action })))
      }
      return actions
    })
    vector(name, { limits: held, steps }, { said, turning: watch.turning(), size: watch.size() })
  })

describe('a turn that stalls', () => {
  story('is told to carry on, then started afresh, then the person is asked, each once', [
    ...hears(0, started('u1')),
    looks(0, 600),
    ...hears(610, ended('u1', 'interrupted')),
    ...hears(620, started('u2')),
    looks(630, 1_230),
    ...hears(1_300, { _tag: 'SessionStarted', threadId: T, sessionId: 's2', agentId: 'codex' }, started('u3')),
    looks(1_320, 2_800),
  ])
  story('starts from the beginning after a turn that ended as turns do', [
    ...hears(0, started('u1')),
    looks(0, 600),
    ...hears(610, ended('u1', 'interrupted')),
    ...hears(620, started('u2')),
    ...hears(700, ended('u2')),
    ...hears(800, started('u3')),
    looks(810, 1_410),
  ])
  story('shows life by what its agent says, and by the CPU its processes use, but not by a trickle of it', [
    ...hears(0, started('u1')),
    ...hears(500, agent({ _tag: 'AgentMessage', text: 'Working' })),
    ...hears(1_100, {
      _tag: 'Streaming',
      threadId: T,
      itemId: 'i',
      sequence: 1,
      kind: 'agent_message',
      agentId: 'codex',
      text: 'W',
    }),
    looks(0, 1_590),
    ...hears(1_600, command('build', 'npm run build')),
    looks(1_620, 4_000, { from: 0, base: 0, per: 0.1 }),
    looks(4_020, 5_220, { from: 4_000, base: 400, per: 0.01 }),
  ])
  story("doesn't take CPU for life while no tool runs", [...hears(0, started('u1')), looks(0, 600, { from: 0, base: 0, per: 1 })])
  story('takes a tree whose CPU fell for one at rest', [
    ...hears(0, started('u1'), command('build', 'npm run build')),
    looks(0, 1_200, { from: 0, base: 9_000, per: -1 }),
  ])
  story('waits longer while a tool runs, and says which', [
    ...hears(0, started('u1'), command('dev', ['npm', 'run', 'dev server']), command('next', 'ls')),
    looks(0, 1_200),
  ])
  story('says a tool that names no command by its title', [
    ...hears(0, started('u1'), agent({ _tag: 'ToolCall', toolCallId: 'f', title: 'Fetch the docs', kind: 'fetch', status: 'pending' })),
    looks(0, 1_200),
  ])
  story("isn't held up by a tool that finished", [
    ...hears(0, started('u1'), command('dev', 'npm test'), done('dev', 'completed', { exitCode: 0 })),
    looks(0, 600),
  ])
  story('is not stalled, and not at work, while it waits on the person', [
    ...hears(0, started('u1'), asks('a1')),
    looks(0, 9_000),
    ...hears(9_010, answered('a1')),
    looks(9_030, 9_630),
  ])
  story('is watched in the next session though a question the last one asked still waits', [
    ...hears(0, started('u1'), asks('q1')),
    ...hears(100, over),
    ...hears(200, started('u2')),
    looks(200, 800),
  ])
  story("isn't stalled by the machine's sleep", [
    ...hears(0, started('u1')),
    looks(0, 300),
    looks(3_600_000, 3_600_000),
    looks(3_600_030, 3_600_600),
  ])
  story("starts afresh where it doesn't stop when asked, and asks the person if it stalls again", [
    ...hears(0, started('u1')),
    looks(0, 660),
    ...hears(700, started('u2')),
    looks(720, 1_320),
  ])
  story('has the person asked where it was started afresh already and ignores a stop', [
    ...hears(0, started('u1')),
    looks(0, 600),
    ...hears(610, started('u2')),
    looks(630, 1_230),
    ...hears(1_240, started('u3', true)),
    looks(1_260, 1_860),
    looks(1_890, 1_920),
  ])
  story('is given its whole grace again once the machine wakes', [
    ...hears(0, started('u1')),
    looks(0, 600),
    looks(3_600_000, 3_600_000),
    looks(3_600_030, 3_600_060),
  ])
  story('says nothing more until the person speaks, once they were asked', [
    ...hears(0, started('u1')),
    looks(0, 600),
    ...hears(620, started('u2')),
    looks(630, 1_230),
    ...hears(1_300, started('u3')),
    looks(1_320, 1_920),
    ...hears(2_000, started('u4')),
    looks(2_010, 5_010),
    ...hears(5_020, ended('u4')),
    ...hears(5_030, started('u5')),
    looks(5_040, 5_990),
    ...hears(6_000, started('u6', true)),
    looks(6_010, 6_610),
  ])
})

describe('the threads it keeps', () => {
  story('lets one go once it has been quiet with no turn for a whole budget of work, but not one waiting on the person', [
    ...hears(0, started('u1')),
    ...hears(10, ended('u1')),
    ...hears(20, over, asks('q1', 't2')),
    looks(30, 6_000),
    looks(6_030, 6_030),
    ...hears(6_100, started('u2')),
  ])
  story('looks only at turns running', [
    ...hears(0, started('u1')),
    ...hears(10, ended('u1')),
    ...hears(15, agent({ _tag: 'AgentMessage', text: 'Done.' }), { _tag: 'Output', threadId: T, itemId: 'i', text: 'ok', dropped: 0 }),
    ...hears(20, over),
    ...hears(25, { _tag: 'PersonSaid', threadId: 't2', inputId: 'in1' }),
    ...hears(25, { _tag: 'AsideMade', threadId: 't3', commandId: 'c1', attentionId: null }),
    looks(30, 3_000),
  ])
  story('acts on each turn running, in the order it heard of them', [
    ...hears(0, started('u1'), { _tag: 'TurnStarted', threadId: 't2', turnId: 'v1' }),
    ...hears(0, { _tag: 'Output', threadId: T, itemId: 'i', text: 'ok', dropped: 0 }),
    looks(0, 600),
  ])
})

describe('an agent going round in circles', () => {
  const times = (ids: string, make: (id: string) => ReadonlyArray<LiveEvent>) => ids.split('').flatMap(make)
  story('is told to try another way, then the person is asked', [
    ...hears(0, started('u1')),
    ...hears(10, ...times('abc', failing)),
    ...hears(20, ended('u1', 'interrupted')),
    ...hears(30, started('u2')),
    ...hears(40, ...times('def', failing)),
  ])
  story('is given its patience back when the person says something', [
    ...hears(0, started('u1')),
    ...hears(10, ...times('abc', failing)),
    ...hears(30, started('u2', true)),
    ...hears(40, ...times('def', failing)),
  ])
  const long = (tail: string) => (id: string) => [command(id, 'npm test'), done(id, 'failed', `${'é'.repeat(3_990)}${tail}${id}`)]
  story('compares what calls gave back by their first 4,000 characters', [
    ...hears(0, started('u1')),
    ...hears(10, ...times('abc', long('0123456789'))),
  ])
  story('tells apart what differs within them', [...hears(0, started('u1')), ...hears(10, ...times('abc', long('0')))])
  story('keeps twelve finished calls to tell by', [
    ...hears(0, started('u1')),
    ...hears(
      10,
      ...times('abcdefghijklmn', (id) => [command(id, `ls ${id}`), done(id, 'completed', 'x')]),
      ...times('opq', (id) => [command(id, 'ls'), done(id, 'failed')]),
    ),
  ])
  story('takes two calls by turns for a circle', [
    ...hears(0, started('u1')),
    ...hears(
      10,
      ...times('abcdef', (id) => [command(id, 'npm test'), done(id, 'completed', { at: id })]),
      ...times('ghijkl', (id) => [command(id, 'gik'.includes(id) ? 'npm run a' : 'npm run b'), done(id, 'completed', 'same')]),
    ),
  ])
  const heardEdit = (change: string) => (id: string) => [
    agent({ _tag: 'ToolCall', toolCallId: id, title: 'Edit board.ts', kind: 'edit', status: 'pending', rawInput: {} }),
    more(id, { rawInput: { file_path: 'board.ts', replace_all: false }, content: [diff(change || id), diff('two', 'b.ts')] }),
    more(id, { status: 'completed', rawOutput: 'Updated.', content: [{ _tag: 'Text', text: 'Updated' }] }),
  ]
  story('tells edits apart by their diff where the input leaves out what they write', [
    ...hears(0, started('u1')),
    ...hears(10, ...times('abcdef', heardEdit(''))),
    ...hears(20, ...times('klmn', heardEdit('x'))),
  ])
  story('tells edits apart by what their input writes', [
    ...hears(0, started('u1')),
    ...hears(
      10,
      ...times('abcd', (id) => [
        whole(id, { status: 'pending' }),
        more(id, { rawInput: { old_string: id } }),
        done(id, 'completed', 'Ok.'),
      ]),
      ...times('ijkl', (id) => [
        whole(id, { status: 'pending' }),
        more(id, { rawInput: { old_string: 'x' } }),
        done(id, 'completed', 'Ok.'),
      ]),
    ),
  ])
  story('tells calls with no input apart by what their diffs change', [
    ...hears(0, started('u1')),
    ...hears(
      10,
      ...times('abcd', (id) => [whole(id, { content: [diff(id)] })]),
      ...times('efgh', (id) => [whole(id, { content: [diff('x')] })]),
    ),
  ])
  story('never takes a call with nothing to tell it by but its title for the same as another', [
    ...hears(0, started('u1')),
    ...hears(10, ...times('abcd', (id) => [whole(id, { status: 'pending', rawInput: null }), done(id, 'failed', null)])),
  ])
  story('reads an update for a call it never heard begin, and a call that came already finished', [
    ...hears(0, started('u1')),
    ...hears(10, ...times('abcd', (id) => [more(id, { status: 'completed', rawInput: { cmd: 'ls docs' } })])),
    ...hears(20, ...times('efg', (id) => [whole(id, { status: 'failed', kind: 'execute', rawInput: { command: 'cargo build' } })])),
  ])
  story('says a server’s tool in plain words, and takes an update with no status for no news of it running', [
    ...hears(0, started('u1'), more('z', { title: 'Late' })),
    ...hears(10, ...times('abc', (id) => [more(id, { title: 'mcp__althar__read_task', status: 'failed', rawInput: { task: 1.5 } })])),
    looks(30, 630),
  ])
})

describe('the budget of work since the person last spoke', () => {
  story('asks the person after too many turns, once, until they say something', [
    ...['u1', 'u2', 'u3', 'u4', 'u5', 'u6', 'u7'].flatMap((turn, at) => hears(at, started(turn))),
    ...hears(10, started('u8', true)),
  ])
  story('says one turn', [...hears(0, started('u1')), ...hears(1, started('u2'))], { turns: 1 })
  story(
    'asks the person after too long at work, not counting waiting on them',
    [
      ...hears(0, started('u1'), command('build', 'npm run build'), asks('a1')),
      looks(0, 3_000, { from: 0, base: 0, per: 1 }),
      ...hears(3_000, answered('a1')),
      looks(3_030, 4_000, { from: 0, base: 0, per: 1 }),
    ],
    { work: 300 },
  )
  story('is whole again when a step starts', [
    ...['u1', 'u2', 'u3', 'u4', 'u5'].flatMap((turn, at) => hears(at, started(turn))),
    { at: 10, fresh: T },
    { at: 10, fresh: 't9' },
    ...hears(11, started('u6')),
  ])
})

describe('the words for a stall', () => {
  it('say how long, and what was running', () => {
    for (const minutes of [0.4, 1, 1.5, 10, 90, 119.6, 120, 150, 360, 361])
      vector(`span: ${minutes}`, { span: minutes * 60_000 }, { said: spanOf(minutes * 60_000) })
    for (const [name, tool] of Object.entries({
      nothing: null,
      'a command': { title: 'Terminal', command: 'npm run dev' },
      'a tool with no command': { title: 'Fetch the docs', command: null },
    }))
      vector(
        `carry on: ${name}`,
        { carryOn: { quietFor: 600_000, tool } },
        { said: carryingOn({ _tag: 'CarryOn', threadId: T, quietFor: 600_000, tool }) },
      )
    vector(
      'redirect',
      { redirect: { repeated: 'npm test', times: 3 } },
      { said: redirecting({ _tag: 'Redirect', threadId: T, repeated: 'npm test', times: 3 }) },
    )
  })

  it('tell a circle by the calls alone', () => {
    const call = (key: string, failed = false, output = 'same'): Finished => ({ key, shown: key, failed, output })
    const all: Readonly<Record<string, ReadonlyArray<Finished>>> = {
      none: [],
      'three failing': [call('a', true), call('a', true), call('a', true)],
      'two failing': [call('a', true), call('a', true)],
      three: [call('a'), call('a'), call('a')],
      four: [call('a'), call('a'), call('a'), call('a')],
      'other ends': [call('a', true, '1'), call('a', true, '2'), call('a', true, '3')],
      'one that came right': [call('a', true), call('a', true), call('a')],
      'by turns': [call('a'), call('b'), call('a'), call('b'), call('a'), call('b')],
      'by turns, five': [call('b'), call('a'), call('b'), call('a'), call('b')],
      'by turns, broken': [call('a'), call('b'), call('a'), call('b'), call('a'), call('c')],
      'by turns, once other': [call('a', false, 'x'), call('b'), call('a'), call('b'), call('a'), call('b')],
    }
    for (const [name, finished] of Object.entries(all)) vector(`circle: ${name}`, { finished }, { repeated: repeated(finished) })
  })
})
