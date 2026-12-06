import type { SessionEvent } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'

import type { LiveEvent } from '../../../src/store/instance/live'
import { spawn } from 'node:child_process'

import {
  cpuTimeOf,
  processListing,
  treeCpuOf,
  treeCpus,
  treeMembers,
  treeMembersOf,
  workedBetween,
} from '../../../src/kit/machine/processTree'
import type { Command, Ended, Started } from '../../../src/kit/machine/spawner'
import {
  type Finished,
  makeStallWatch,
  repeated,
  spanOf,
  type StallAction,
  type StallLimits,
} from '../../../src/sessions/stalls/stallWatch'
import { Duration, Effect, Fiber } from 'effect'
import { TestClock } from 'effect/testing'

/** Windows, where what some tests stand on isn't (each says what). */
const windows = process.platform === 'win32'

const LIMITS: StallLimits = {
  quiet: 600,
  quietInTool: 1_200,
  cancelGrace: 60,
  asleepAfter: 90,
  work: 6_000,
  turns: 5,
  busyShare: 0.05,
}

const T = 't1'
const started = (turnId: string, byPerson = false): LiveEvent => ({ _tag: 'TurnStarted', threadId: T, turnId, byPerson })
const ended = (turnId: string, state = 'completed'): LiveEvent => ({ _tag: 'TurnEnded', threadId: T, turnId, state })
const agent = (event: SessionEvent): LiveEvent => ({ _tag: 'Agent', threadId: T, event })
const said: LiveEvent = agent({ _tag: 'AgentMessage', text: 'Working' })
const command = (id: string, line: string): LiveEvent =>
  agent({ _tag: 'ToolCall', toolCallId: id, title: line, kind: 'execute', status: 'in_progress', rawInput: { command: line } })
const done = (id: string, status: 'completed' | 'failed', output: unknown): LiveEvent =>
  agent({ _tag: 'ToolCallUpdate', toolCallId: id, status, rawOutput: output })

/** A watch, looked at every 30 milliseconds from 0 as `at` says, with no CPU to tell by unless given. */
const watching = (limits: StallLimits = LIMITS) => {
  const watch = makeStallWatch(limits)
  const looks = (from: number, to: number, cpu: (now: number) => number | null = () => null) => {
    const actions: Array<StallAction> = []
    for (let now = from; now <= to; now += 30) actions.push(...watch.look(now, () => cpu(now)))
    return actions
  }
  return { watch, looks }
}

const tags = (actions: ReadonlyArray<StallAction>) => actions.map((action) => action._tag)

describe('a turn that stalls', () => {
  it('is told to carry on, then started afresh, then the person is asked, each once', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    assert.deepStrictEqual(looks(0, 570), [])
    assert.deepStrictEqual(looks(600, 600), [{ _tag: 'CarryOn', threadId: T, quietFor: 600, tool: null }])
    // Stopped as asked, it is told to carry on in a turn of its own.
    watch.observe(ended('u1', 'interrupted'), 610)
    watch.observe(started('u2'), 620)
    assert.deepStrictEqual(looks(630, 1_200), [])
    assert.deepStrictEqual(looks(1_230, 1_230), [{ _tag: 'Restart', threadId: T, why: 'stalled' }])
    watch.observe({ _tag: 'SessionStarted', threadId: T, sessionId: 's2', agentId: 'codex' }, 1_300)
    watch.observe(started('u3'), 1_300)
    assert.deepStrictEqual(tags(looks(1_320, 1_920)), ['GiveUp'])
    assert.deepStrictEqual(looks(1_950, 1_950), [])
  })

  it('gives up with what it tried', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    looks(0, 600)
    watch.observe(started('u2'), 610)
    looks(630, 1_230)
    watch.observe(started('u3'), 1_300)
    assert.deepStrictEqual(looks(1_320, 1_920), [
      { _tag: 'GiveUp', threadId: T, why: 'stalled', detail: null, tried: ['carried_on', 'restarted'] },
    ])
  })

  it('starts from the beginning after a turn that ended as turns do', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    assert.deepStrictEqual(tags(looks(0, 600)), ['CarryOn'])
    watch.observe(ended('u1', 'interrupted'), 610)
    watch.observe(started('u2'), 620)
    watch.observe(ended('u2'), 700)
    watch.observe(started('u3'), 800)
    assert.deepStrictEqual(tags(looks(810, 1_410)), ['CarryOn'])
  })

  it('shows life by what its agent says, and by the CPU its processes use, but not by a trickle of it', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    watch.observe(said, 500)
    watch.observe({ _tag: 'Streaming', threadId: T, itemId: 'i', sequence: 1, kind: 'agent_message', agentId: 'codex', text: 'W' }, 1_100)
    assert.deepStrictEqual(looks(0, 1_590), [])
    // A build: a tenth of a CPU at every look, while the command runs.
    watch.observe(command('build', 'npm run build'), 1_600)
    assert.deepStrictEqual(
      looks(1_620, 4_000, (now) => now * 0.1),
      [],
    )
    // Idle, a hundredth of one: it stalls.
    assert.deepStrictEqual(tags(looks(4_020, 5_220, (now) => 400 + (now - 4_000) * 0.01)), ['CarryOn'])
  })

  it("doesn't take CPU for life while no tool runs: that's what the agent left running, such as a dev server", () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    assert.deepStrictEqual(tags(looks(0, 600, (now) => now)), ['CarryOn'])
  })

  it('waits longer while a tool runs, and says which', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    watch.observe(command('dev', 'npm run dev'), 0)
    assert.deepStrictEqual(looks(0, 1_170), [])
    assert.deepStrictEqual(looks(1_200, 1_200), [
      { _tag: 'CarryOn', threadId: T, quietFor: 1_200, tool: { title: 'npm run dev', command: 'npm run dev' } },
    ])
    // One that finished doesn't hold the turn up.
    const other = watching()
    other.watch.observe(started('u1'), 0)
    other.watch.observe(command('dev', 'npm test'), 0)
    other.watch.observe(done('dev', 'completed', { exitCode: 0 }), 0)
    assert.deepStrictEqual(other.looks(0, 600), [{ _tag: 'CarryOn', threadId: T, quietFor: 600, tool: null }])
  })

  it('is not stalled, and not at work, while it waits on the person', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    watch.observe({ _tag: 'AttentionNeeded', threadId: T, attentionId: 'a1', title: 'Run make deploy', reason: 'Deploying asks.' }, 0)
    assert.deepStrictEqual(looks(0, 9_000), [])
    watch.observe({ _tag: 'AttentionClosed', threadId: T, attentionId: 'a1', outcome: 'answered' }, 9_010)
    assert.deepStrictEqual(tags(looks(9_030, 9_630)), ['CarryOn'])
  })

  it('watches the next session on the thread though a question the last one asked still waits', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    watch.observe({ _tag: 'AttentionNeeded', threadId: T, attentionId: 'q1', title: 'Which database?', reason: 'The agent asks.' }, 0)
    watch.observe({ _tag: 'SessionEnded', threadId: T, sessionId: 's1', state: 'completed' }, 100)
    watch.observe(started('u2'), 200)
    assert.deepStrictEqual(tags(looks(200, 800)), ['CarryOn'])
  })

  it("doesn't count the machine's sleep as silence", () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    assert.deepStrictEqual(looks(0, 300), [])
    // The next look comes an hour late.
    assert.deepStrictEqual(looks(3_600_000, 3_600_000), [])
    assert.deepStrictEqual(looks(3_600_030, 3_600_570), [])
    assert.deepStrictEqual(tags(looks(3_600_600, 3_600_600)), ['CarryOn'])
  })

  it("starts afresh one that doesn't stop when asked, and asks the person if it stalls again", () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    assert.deepStrictEqual(tags(looks(0, 600)), ['CarryOn'])
    assert.deepStrictEqual(looks(630, 630), [])
    assert.deepStrictEqual(looks(660, 660), [{ _tag: 'Restart', threadId: T, why: 'ignored_stop' }])
    watch.observe(started('u2'), 700)
    assert.deepStrictEqual(tags(looks(720, 1_320)), ['GiveUp'])
  })

  it('lets a thread go once it has been quiet with no turn for a whole budget of work, but not one waiting on the person', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    watch.observe(ended('u1'), 10)
    watch.observe({ _tag: 'SessionEnded', threadId: T, sessionId: 's1', state: 'completed' }, 20)
    watch.observe({ _tag: 'AttentionNeeded', threadId: 't2', attentionId: 'q1', title: 'Which database?', reason: 'The agent asks.' }, 20)
    looks(30, 6_000)
    assert.strictEqual(watch.size(), 2)
    looks(6_030, 6_030)
    assert.strictEqual(watch.size(), 1)
    // Heard from again, it is watched afresh.
    watch.observe(started('u2'), 6_100)
    assert.deepStrictEqual(watch.turning(), [T])
  })

  it('looks only at turns running', () => {
    const { watch, looks } = watching()
    watch.observe(started('u1'), 0)
    watch.observe(ended('u1'), 10)
    watch.observe({ _tag: 'SessionEnded', threadId: T, sessionId: 's1', state: 'completed' }, 20)
    assert.deepStrictEqual(watch.turning(), [])
    assert.deepStrictEqual(looks(0, 3_000), [])
  })
})

describe('an agent going round in circles', () => {
  const failing = (id: string) => [command(id, 'npm test'), done(id, 'failed', { exitCode: 1, output: '1 failing' })]

  it('is told to try another way, then the person is asked', () => {
    const { watch } = watching()
    watch.observe(started('u1'), 0)
    const first = [...failing('a'), ...failing('b'), ...failing('c')].flatMap((event) => watch.observe(event, 10))
    assert.deepStrictEqual(first, [{ _tag: 'Redirect', threadId: T, repeated: 'npm test', times: 3 }])
    watch.observe(ended('u1', 'interrupted'), 20)
    watch.observe(started('u2'), 30)
    const again = [...failing('d'), ...failing('e'), ...failing('f')].flatMap((event) => watch.observe(event, 40))
    assert.deepStrictEqual(again, [{ _tag: 'GiveUp', threadId: T, why: 'looping', detail: 'npm test', tried: ['redirected'] }])
  })

  it('compares what calls gave back by their first 4,000 characters', () => {
    const { watch } = watching()
    watch.observe(started('u1'), 0)
    const long = (id: string, tail: string) => [command(id, 'npm test'), done(id, 'failed', `${'x'.repeat(4_000)}${tail}`)]
    const actions = [...long('a', '1'), ...long('b', '2'), ...long('c', '3')].flatMap((event) => watch.observe(event, 10))
    assert.deepStrictEqual(tags(actions), ['Redirect'])
  })

  it('is given its patience back when the person says something', () => {
    const { watch } = watching()
    watch.observe(started('u1'), 0)
    ;[...failing('a'), ...failing('b'), ...failing('c')].forEach((event) => watch.observe(event, 10))
    watch.observe(started('u2', true), 30)
    const again = [...failing('d'), ...failing('e'), ...failing('f')].flatMap((event) => watch.observe(event, 40))
    assert.deepStrictEqual(tags(again), ['Redirect'])
  })

  it('is told by the same call to the same end, three times failing or four however it went, or two taking turns', () => {
    const call = (key: string, failed = false, output = 'same'): Finished => ({ key, shown: key, failed, output })
    assert.deepStrictEqual(repeated([call('a', true), call('a', true), call('a', true)]), { shown: 'a', times: 3 })
    assert.isNull(repeated([call('a', true), call('a', true)]))
    assert.isNull(repeated([call('a'), call('a'), call('a')]))
    assert.deepStrictEqual(repeated([call('a'), call('a'), call('a'), call('a')]), { shown: 'a', times: 4 })
    // A different output is a different end: the agent is getting somewhere.
    assert.isNull(repeated([call('a', true, '1'), call('a', true, '2'), call('a', true, '3')]))
    assert.deepStrictEqual(repeated([call('a'), call('b'), call('a'), call('b'), call('a'), call('b')]), {
      shown: 'a` and `b',
      times: 3,
    })
    assert.isNull(repeated([call('a'), call('b'), call('a'), call('b'), call('a'), call('c')]))
    assert.isNull(repeated([]))
  })

  const edit = (id: string, path: string, change: string) => [
    agent({ _tag: 'ToolCall', toolCallId: id, title: `Edit ${path}`, kind: 'edit', status: 'pending' }),
    agent({ _tag: 'ToolCallUpdate', toolCallId: id, rawInput: { file_path: path, old_string: change, new_string: `${change}!` } }),
    done(id, 'completed', `The file ${path} has been updated successfully.`),
  ]

  it('tells edits apart by what they change, not by their title and the same reply, with their text in the input', () => {
    const { watch } = watching()
    watch.observe(started('u1'), 0)
    const oneFile = ['a', 'b', 'c', 'd'].flatMap((change) => edit(change, 'src/board.ts', change))
    assert.deepStrictEqual(
      oneFile.flatMap((event) => watch.observe(event, 10)),
      [],
    )
    const byTurns = ['e', 'f', 'g', 'h', 'i', 'j'].flatMap((change, index) =>
      edit(change, index % 2 === 0 ? 'Card.tsx' : 'Card.test.tsx', change),
    )
    assert.deepStrictEqual(
      byTurns.flatMap((event) => watch.observe(event, 20)),
      [],
    )
    // The same change, again and again, is going round in circles.
    const same = ['k', 'l', 'm', 'n'].flatMap((id) => edit(id, 'src/board.ts', 'x'))
    assert.deepStrictEqual(tags(same.flatMap((event) => watch.observe(event, 30))), ['Redirect'])
  })

  /*
   * An edit as Claude Code sends it to Althar: its adapter leaves the file
   * text out of the input for a client that asks as Althar does, so every
   * edit to a file has the same input and the same reply, and only its diff
   * says what it changes. The reply's content is only words.
   */
  const heardEdit = (id: string, path: string, change: string) => [
    agent({ _tag: 'ToolCall', toolCallId: id, title: `Edit ${path}`, kind: 'edit', status: 'pending', rawInput: {} }),
    agent({
      _tag: 'ToolCallUpdate',
      toolCallId: id,
      rawInput: { file_path: path, replace_all: false },
      content: [{ _tag: 'Diff', path, created: false, change }],
    }),
    agent({
      _tag: 'ToolCallUpdate',
      toolCallId: id,
      status: 'completed',
      rawOutput: `The file ${path} has been updated successfully.`,
      content: [{ _tag: 'Text', text: 'Updated' }],
    }),
  ]

  it('tells edits apart by their diff where the input leaves out what they write', () => {
    const { watch } = watching()
    watch.observe(started('u1'), 0)
    const oneFile = ['a', 'b', 'c', 'd', 'e', 'f'].flatMap((change) => heardEdit(change, 'src/board.ts', change))
    assert.deepStrictEqual(
      oneFile.flatMap((event) => watch.observe(event, 10)),
      [],
    )
    // The same change, again and again, is still going round in circles.
    const same = ['k', 'l', 'm', 'n'].flatMap((id) => heardEdit(id, 'src/board.ts', 'x'))
    assert.deepStrictEqual(tags(same.flatMap((event) => watch.observe(event, 20))), ['Redirect'])
  })

  it('never takes a call with nothing to tell it by but its title for the same as another', () => {
    const { watch } = watching()
    watch.observe(started('u1'), 0)
    const bare = ['a', 'b', 'c', 'd'].flatMap((id) => [
      agent({ _tag: 'ToolCall', toolCallId: id, title: 'Thinking', kind: 'think', status: 'pending' }),
      done(id, 'failed', null),
    ])
    assert.deepStrictEqual(
      bare.flatMap((event) => watch.observe(event, 10)),
      [],
    )
  })

  it('reads a call by its command, with its input sent late as some agents do', () => {
    const { watch } = watching()
    watch.observe(started('u1'), 0)
    const events = ['a', 'b', 'c'].flatMap((id) => [
      agent({ _tag: 'ToolCall', toolCallId: id, title: 'Terminal', kind: 'execute', status: 'pending' }),
      agent({ _tag: 'ToolCallUpdate', toolCallId: id, rawInput: { command: 'cargo build' } }),
      done(id, 'failed', { exitCode: 101 }),
    ])
    assert.deepStrictEqual(
      events.flatMap((event) => watch.observe(event, 10)),
      [{ _tag: 'Redirect', threadId: T, repeated: 'cargo build', times: 3 }],
    )
  })
})

describe('the budget of work since the person last spoke', () => {
  it('asks the person after too many turns, once, until they say something', () => {
    const { watch } = watching()
    const actions = ['u1', 'u2', 'u3', 'u4', 'u5', 'u6', 'u7'].flatMap((turn, index) => watch.observe(started(turn), index))
    assert.deepStrictEqual(actions, [{ _tag: 'GiveUp', threadId: T, why: 'over_budget', detail: '5 turns', tried: [] }])
    assert.deepStrictEqual(watch.observe(started('u8', true), 10), [])
    const one = makeStallWatch({ ...LIMITS, turns: 1 })
    one.observe(started('u1'), 0)
    assert.deepStrictEqual(one.observe(started('u2'), 1), [
      { _tag: 'GiveUp', threadId: T, why: 'over_budget', detail: 'a turn', tried: [] },
    ])
  })

  it('asks the person after too long at work, not counting waiting on them', () => {
    const { watch, looks } = watching({ ...LIMITS, work: 300 })
    watch.observe(started('u1'), 0)
    watch.observe(command('build', 'npm run build'), 0)
    watch.observe({ _tag: 'AttentionNeeded', threadId: T, attentionId: 'a1', title: 'Push', reason: 'Asks.' }, 0)
    assert.deepStrictEqual(
      looks(0, 3_000, (now) => now),
      [],
    )
    watch.observe({ _tag: 'AttentionClosed', threadId: T, attentionId: 'a1', outcome: 'answered' }, 3_000)
    assert.deepStrictEqual(
      looks(3_030, 3_330, (now) => now),
      [{ _tag: 'GiveUp', threadId: T, why: 'over_budget', detail: 'a minute', tried: [] }],
    )
    assert.deepStrictEqual(
      looks(3_360, 4_000, (now) => now),
      [],
    )
  })

  it('is whole again when a step starts', () => {
    const { watch } = watching()
    ;['u1', 'u2', 'u3', 'u4', 'u5'].forEach((turn, index) => watch.observe(started(turn), index))
    watch.fresh(T, 10)
    assert.deepStrictEqual(watch.observe(started('u6'), 11), [])
  })
})

describe('the words for a stall', () => {
  it('say how long', () => {
    assert.strictEqual(spanOf(6 * 60 * 60_000), '6 hours')
    assert.strictEqual(spanOf(90 * 60_000), '90 minutes')
    assert.strictEqual(spanOf(10 * 60_000), '10 minutes')
    assert.strictEqual(spanOf(40_000), 'a minute')
  })
})

describe('the CPU an agent uses', () => {
  it('reads ps', () => {
    assert.strictEqual(cpuTimeOf('0:01.50'), 1_500)
    assert.strictEqual(cpuTimeOf('1:02:03.45'), 3_723_450)
    assert.strictEqual(cpuTimeOf('2-01:00:00'), 176_400_000)
    assert.strictEqual(cpuTimeOf('00:00:07'), 7_000)
    assert.isNull(cpuTimeOf('soon'))
  })

  it('adds up a process and everything it started', () => {
    const listing = [
      '  1     0  9:00.00',
      ' 10     1  0:01.00',
      ' 11    10  0:02.00',
      ' 12    11  0:00.50',
      ' 13     1  0:09.00',
      'junk',
    ].join('\n')
    assert.strictEqual(treeCpuOf(listing, 10), 3_500)
    assert.strictEqual(treeCpuOf(listing, 12), 500)
    assert.isNull(treeCpuOf(listing, 99))
  })

  it('keeps each process of a tree apart, and tells work from a tree that only lost a process', () => {
    const listing = [' 10     1  0:01.00', ' 11    10  0:02.00', ' 12    11  0:00.50', ' 13     1  0:09.00'].join('\n')
    assert.deepStrictEqual(
      [...(treeMembersOf(listing, 10) ?? [])],
      [
        [10, 1_000],
        [11, 2_000],
        [12, 500],
      ],
    )
    const before = new Map([
      [10, 1_000],
      [11, 2_000],
    ])
    // The same processes standing still: no work. A little time, short of 5% of a core over 5 seconds: none either.
    assert.isFalse(workedBetween(before, new Map(before), 5_000, 0.05))
    assert.isFalse(
      workedBetween(
        before,
        new Map([
          [10, 1_200],
          [11, 2_000],
        ]),
        5_000,
        0.05,
      ),
    )
    assert.isTrue(
      workedBetween(
        before,
        new Map([
          [10, 1_300],
          [11, 2_000],
        ]),
        5_000,
        0.05,
      ),
    )
    // A worker that began or ended is work, though the tree's total fell: a runner's workers are gone by the next reading.
    assert.isTrue(workedBetween(before, new Map([[10, 1_000]]), 5_000, 0.05))
    assert.isTrue(
      workedBetween(
        before,
        new Map([
          [10, 1_000],
          [12, 0],
        ]),
        5_000,
        0.05,
      ),
    )
    // An exited child's time leaving doesn't hide a survivor's: each is taken by itself.
    assert.isTrue(
      workedBetween(
        new Map([
          [10, 1_000],
          [11, 9_000],
        ]),
        new Map([
          [10, 2_000],
          [11, 9_000],
        ]),
        2_000,
        0.05,
      ),
    )
  })

  // Not on Windows: a tree's processes are read with ps, which Windows hasn't: how busy an agent is there is still to come.
  it.effect.skipIf(windows)('reads each process of the trees asked for, null for one that is gone, and nothing for none', () =>
    Effect.gen(function* () {
      const members = yield* treeMembers([process.pid, 2 ** 22 + 12_345])
      assert.isTrue((members.get(process.pid) ?? new Map()).has(process.pid))
      assert.isNull(members.get(2 ** 22 + 12_345))
      assert.strictEqual((yield* treeMembers([])).size, 0)
    }),
  )

  it('walks a tree once, though a listing loops back on itself', () => {
    const looped = [' 10    11  0:01.00', ' 11    10  0:02.00'].join('\n')
    assert.deepStrictEqual(
      [...(treeMembersOf(looped, 10) ?? [])],
      [
        [10, 1_000],
        [11, 2_000],
      ],
    )
  })

  // Not on Windows: a tree's processes are read with ps, which Windows hasn't: how busy an agent is there is still to come.
  it.live.skipIf(windows)('tells a server sitting idle from a busy loop and a runner of short-lived workers, in real processes', () =>
    Effect.gen(function* () {
      const start = (script: string) => spawn('sh', ['-c', script], { stdio: 'ignore' })
      // Each ends by itself once this worker is gone, so a run cut short leaves no loop spinning on the machine.
      const idle = start('sleep 60')
      const busy = start('while kill -0 $PPID 2>/dev/null; do :; done')
      const runner = start('while kill -0 $PPID 2>/dev/null; do sleep 0.05; done')
      try {
        const pids = [idle, busy, runner].map((child) => child.pid ?? 0)
        yield* Effect.sleep('300 millis')
        // Readings a moment apart rather than one pair: a runner's short-lived worker is caught only by a reading that
        // finds it alive, so the watch looks often, and one pair a good while apart can miss every worker it started.
        // 430ms isn't a multiple of the runner's 50ms sleep, so the readings don't land in the same gap between workers.
        const readings = yield* Effect.forEach([0, 1, 2, 3, 4, 5], (n) =>
          Effect.tap(treeMembers(pids), () => (n === 5 ? Effect.void : Effect.sleep('430 millis'))),
        )
        const worked = pids.map((pid) =>
          readings.some((after, index) => {
            const before = readings[index - 1]?.get(pid)
            const now = after.get(pid)
            return before != null && now != null && workedBetween(before, now, 430, 0.05)
          }),
        )
        assert.deepStrictEqual(worked, [false, true, true])
      } finally {
        for (const child of [idle, busy, runner]) child.kill('SIGKILL')
      }
    }),
  )

  // Not on Windows: a tree's processes are read with ps, which Windows hasn't: how busy an agent is there is still to come.
  it.effect.skipIf(windows)('reads every process asked for from the machine, in one listing', () =>
    Effect.gen(function* () {
      const used = yield* treeCpus([process.pid, 2 ** 22 + 12_345])
      assert.isNotNull(used.get(process.pid))
      assert.isNull(used.get(2 ** 22 + 12_345))
      assert.strictEqual((yield* treeCpus([])).size, 0)
    }),
  )
})

describe('the listing a tree is read from', () => {
  const ended = (more: Partial<Ended> = {}): Ended => ({ code: 0, signal: null, error: null, stdout: '', stderr: '', over: false, ...more })
  /** A runner the test stands in for: what it was asked to start, and how often it was asked to stop. */
  const runner = (result: Promise<Ended>) => {
    const asked: Array<Command> = []
    let stops = 0
    return {
      start: (command: Command): Started => {
        asked.push(command)
        return { result, stop: () => void (stops += 1) }
      },
      asked,
      stops: () => stops,
    }
  }

  it.effect('starts ps on the runner’s thread, as background work, and reads the trees from what it printed', () =>
    Effect.gen(function* () {
      const ps = runner(Promise.resolve(ended({ stdout: ' 10     1  0:01.00\n 12    10  0:00.50\n' })))
      assert.strictEqual(yield* processListing(ps.start), ' 10     1  0:01.00\n 12    10  0:00.50\n')
      assert.deepInclude(ps.asked[0], { command: 'ps', args: ['-A', '-o', 'pid=,ppid=,time='], detached: false })
      assert.isUndefined(ps.asked[0]?.first)
      assert.deepStrictEqual(
        [...(yield* treeCpus([10, 11], processListing(ps.start)))],
        [
          [10, 1_500],
          [11, null],
        ],
      )
      assert.deepStrictEqual([...((yield* treeMembers([12], processListing(ps.start))).get(12) ?? [])], [[12, 500]])
    }),
  )

  it.effect('says nothing where ps failed, couldn’t start or printed more than Althar reads, and nothing of any tree then', () =>
    Effect.gen(function* () {
      for (const end of [ended({ code: 1 }), ended({ error: { message: 'spawn ps ENOENT', code: 'ENOENT' } }), ended({ over: true })])
        assert.isNull(yield* processListing(runner(Promise.resolve(end)).start))
      const failing = processListing(runner(Promise.resolve(ended({ code: 1 }))).start)
      assert.deepStrictEqual([...(yield* treeCpus([10], failing))], [[10, null]])
      assert.deepStrictEqual([...(yield* treeMembers([10], failing))], [[10, null]])
    }),
  )

  it.effect('stops waiting for ps after ten seconds, and stops it', () =>
    Effect.gen(function* () {
      const ps = runner(new Promise<Ended>(() => undefined))
      const reading = yield* Effect.forkChild(processListing(ps.start))
      yield* TestClock.adjust(Duration.seconds(10))
      assert.isNull(yield* Fiber.join(reading))
      assert.strictEqual(ps.stops(), 1)
    }),
  )

  it.effect('stops ps when what waits for it no longer does', () =>
    Effect.gen(function* () {
      const ps = runner(new Promise<Ended>(() => undefined))
      const reading = yield* Effect.forkChild(processListing(ps.start))
      yield* Effect.yieldNow
      yield* Fiber.interrupt(reading)
      assert.strictEqual(ps.stops(), 1)
    }),
  )
})
