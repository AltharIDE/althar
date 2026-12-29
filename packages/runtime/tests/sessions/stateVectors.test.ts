import { AgentExited, AgentRequestFailed, agents, type ConfigOption, type SessionEvent } from '@althar/provider-adapters'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Option, Queue } from 'effect'

import {
  canCompactWhileIdle,
  errorClassOf,
  heardContext,
  heldFor,
  idleCompactionDue,
  markCompacted,
  optionValue,
  type Running,
} from '../../src/sessions/state'
import { makeThreadMoves } from '../../src/sessions/turns/threadMoves'

/*
 * What a running session keeps and works out with no agent asked, for the Rust to do the same
 * (apps/runtime/crates/sessions/tests/state.rs): its agent's context, when one at rest compacts, what its options are held
 * at, how a failed turn is classed, and its task's moves.
 */

const FILE = new URL('../../../../apps/runtime/crates/sessions/tests/vectors/state.json', import.meta.url)
const { kept, vector } = vectors(FILE)
afterAll(kept)

const LEAD = { role: 'task', review: null }
const REVIEW = {
  role: 'task',
  review: {
    repository: ['acme', 'app'],
    number: 12,
    url: 'https://github.com/acme/app/pull/12',
    title: 'Count from zero',
    author: 'someone',
    member: true,
    fork: null,
    outside: false,
    head: 'a'.repeat(40),
    base: 'main',
    baseCommit: 'b'.repeat(40),
    additions: 3,
    deletions: 1,
    changedFiles: 1,
    words: { noun: 'pull request', short: 'PR', prefix: '#' },
  },
}
const HELPER = { role: 'task', review: null, helper: { name: 'tests', brief: 'Run them', change: null } }
const COORDINATOR = { role: 'coordinator', folder: { folder: '/work/coordinator', repositories: [] } }
const REVIEWER = { role: 'reviewer' }

/** As much of a session as these read, at rest and told what a lead is. */
const session = (thread: object, more: object = {}) =>
  ({
    thread,
    entry: { definition: { id: 'codex', strategy: { compacts: true } } },
    context: null,
    brief: undefined,
    nextLead: undefined,
    settingLead: false,
    stopping: false,
    moved: false,
    handover: 'none',
    deliveryHeld: null,
    callsOpen: new Set(),
    turnEndedAt: null,
    openedAt: 1_000,
    workedAt: null,
    idleTouchedAt: 0,
    timeTold: { at: 1, zone: 'UTC' },
    instructionsTold: 'Be brief.',
    ...more,
  }) as unknown as Running

const usage = (used: number, size: number): SessionEvent => ({ _tag: 'ContextUsage', used, size })
const compaction = (status: 'in_progress' | 'completed' | 'failed' | 'cancelled'): SessionEvent => ({
  _tag: 'Compaction',
  compactionId: 'c1',
  status,
})
const FULL = usage(200_000, 1_000_000)

describe('the context a session keeps', () => {
  const heard = (name: string, thread: object, events: ReadonlyArray<SessionEvent>, compactAttempted = false) =>
    it(name, () => {
      const running = session(thread, { compactAttempted })
      const said = events.map((event) => {
        heardContext(running, event)
        return {
          context: running.context,
          commands: running.commands ?? null,
          compactAttempted: running.compactAttempted ?? false,
          nativeCompacting: running.nativeCompacting ?? false,
          owes: running.compacted !== undefined,
          told: running.timeTold !== undefined && running.instructionsTold !== undefined,
          canCompact: canCompactWhileIdle(running),
        }
      })
      vector(`heard: ${name}`, { thread, events, compactAttempted }, { said })
    })
  heard('a lead fills up, compacts and is told again', LEAD, [
    usage(199_999, 1_000_000),
    FULL,
    compaction('in_progress'),
    compaction('completed'),
    usage(20_000, 1_000_000),
    FULL,
  ])
  heard('a coordinator, by the share of its window alone', COORDINATOR, [FULL, usage(800_000, 1_000_000), compaction('completed')])
  heard('one asked already, still full', LEAD, [FULL], true)
  heard('one asked already, with room again', LEAD, [usage(10, 1_000), usage(800, 1_000)], true)
  for (const [name, thread] of Object.entries({ 'a review’s lead': REVIEW, 'a helper': HELPER, 'a reviewer': REVIEWER }))
    heard(`${name} compacts, and owes no records`, thread, [usage(900, 1_000), compaction('completed')])
  heard('a compaction that failed, and one cancelled', LEAD, [
    FULL,
    compaction('in_progress'),
    compaction('failed'),
    compaction('in_progress'),
    compaction('cancelled'),
  ])
  heard('commands, and what is no news of either', LEAD, [
    { _tag: 'CommandsSeen', commands: [{ name: 'review', said: '/review', skill: true }] },
    { _tag: 'AgentMessage', text: 'Done.' },
    { _tag: 'CommandsSeen', commands: [] },
    usage(0, 0),
  ])

  it('owes its records again for a compaction since they were told', () => {
    const running = session(LEAD)
    markCompacted(running)
    const first = running.compacted
    markCompacted(running)
    vector('marked twice', { marked: 2 }, { same: running.compacted === first, owes: running.compacted !== undefined })
  })
})

describe('a session at rest', () => {
  it('compacts with nothing else under way', () => {
    const context = { used: 900, size: 1_000 }
    const cases: Readonly<Record<string, object>> = {
      'nothing else': {},
      stopping: { stopping: true },
      'a brief to tell': { brief: { text: 'You lead this.', closing: 'Begin.' } },
      'another lead next': { nextLead: { agentId: 'codex' } },
      'its lead being set': { settingLead: true },
      moved: { moved: true },
      'being handed over': { handover: 'under_way' },
      held: { deliveryHeld: 'transient' },
      'a call open': { callsOpen: new Set(['call-1']) },
      'asked already': { compactAttempted: true },
      'compacting itself': { nativeCompacting: true },
      'an agent that has no such command': { entry: { definition: { strategy: { compacts: false } } } },
      'with room': { context: { used: 1, size: 1_000 } },
      'its context not said': { context: null },
    }
    for (const [name, more] of Object.entries(cases))
      vector(`rests: ${name}`, { rests: name }, { can: canCompactWhileIdle(session(LEAD, { context, ...more })) })
  })

  it('is idle since it was last in use', () => {
    const cases: Readonly<Record<string, object>> = {
      opened: { openedAt: 1_000 },
      'a turn ended': { openedAt: 5_000, turnEndedAt: 2_000 },
      'worked since': { turnEndedAt: 2_000, workedAt: 3_000 },
      'words accepted since': { turnEndedAt: 2_000, workedAt: 3_000, idleTouchedAt: 4_000 },
    }
    for (const [name, more] of Object.entries(cases))
      for (const now of [1_999, 2_000, 3_000, 4_000, 5_000]) {
        const last = { openedAt: 1_000, turnEndedAt: null, workedAt: null, idleTouchedAt: 0, ...more }
        const running = session(LEAD, { context: { used: 900, size: 1_000 }, ...last })
        vector(`idle: ${name}, at ${now}`, { idle: last, now, idleFor: 1_000 }, { due: idleCompactionDue(running, now, 1_000) })
      }
  })
})

describe('what a session’s options are held at', () => {
  it('is what the registry says, and the reader’s mode for a role that only reads', () => {
    const own = Object.values(agents).map(({ id, modes, options }) => [id, { modes, options }] as const)
    const modes = { ask: 'ask', readOnly: 'plan', reader: 'plan' }
    const options = { mode: 'mode', model: 'model', held: { mode: 'ask', yolo: 'false' } }
    for (const [name, definition] of [...own, ['one whose mode is held', { modes, options }] as const])
      for (const reads of [false, true])
        vector(
          `held: ${name}, ${reads ? 'reading' : 'working'}`,
          { held: definition, reads },
          { held: heldFor(definition as Parameters<typeof heldFor>[0], reads).held ?? {} },
        )
  })

  it('are read where they are a choice', () => {
    const option = (id: string, type: 'select' | 'boolean', currentValue: string | boolean): ConfigOption =>
      ({ id, name: id, type, currentValue, values: [], choices: [] }) as ConfigOption
    const options = [option('model', 'select', 'large'), option('fast', 'boolean', true)]
    for (const id of ['model', 'fast', 'effort', undefined])
      vector(`option: ${id ?? 'none'}`, { option: id ?? null }, { value: optionValue(options, id) })
  })
})

describe('why a turn failed', () => {
  it('is a class for the record', () => {
    for (const failure of [
      'usage_limit',
      'context_full',
      'session_lost',
      'auth_required',
      'invalid_request',
      'transient',
      'unknown',
    ] as const) {
      const error = new AgentRequestFailed({ method: 'session/prompt', failure, message: 'No' })
      vector(`class: ${failure}`, { failed: 'request', failure }, { class: errorClassOf(Option.some(error), true) })
    }
    const exited = new AgentExited({ code: 1, signal: null, stderr: '' })
    vector('class: exited', { failed: 'exited' }, { class: errorClassOf(Option.some(exited), true) })
    for (const [name, _tag] of Object.entries({ busy: 'TurnInProgress', start: 'AgentStartFailed', option: 'OptionUnavailable' }))
      vector(`class: ${name}`, { failed: name }, { class: errorClassOf(Option.some({ _tag }), true) })
  })
})

describe('a task that moves under its session', () => {
  const NEXT = { agentId: 'codex', model: 'small' }
  const steps = (name: string, more: object, all: ReadonlyArray<ReadonlyArray<unknown>>) =>
    it.effect(name, () =>
      Effect.gen(function* () {
        const wake = yield* Queue.unbounded<void>()
        const running = session(LEAD, { wake, turnRunning: false, leadHeld: false, ...more })
        const moves = makeThreadMoves(new Map([['t1', running]]))
        const said: Array<unknown> = []
        for (const [step, given] of all) {
          if (step === 'moved') yield* moves.moved('t1', given as { model?: string } | undefined)
          if (step === 'hold') said.push(yield* moves.holdForMove('t1'))
          if (step === 'done') {
            yield* moves.moveDone('t1')
            said.push((yield* Queue.clear(wake)).length === 1)
          }
        }
        const { moved, moving, movedLead, nextLead } = running
        vector(
          `moves: ${name}`,
          { moves: all, ...more },
          { said, moved, moving: moving ?? false, movedLead: movedLead ?? null, nextLead: nextLead ?? null },
        )
      }),
    )
  steps('held, and let go', {}, [['hold'], ['done'], ['done']])
  steps('a turn running', { turnRunning: true }, [['hold'], ['done']])
  steps('a turn being delivered', { leadHeld: true }, [['hold']])
  steps('moved, with the pick for its next turn kept', { nextLead: NEXT }, [['hold'], ['moved'], ['done']])
  steps('moved to a pick of its own', { nextLead: NEXT }, [['moved', { model: 'large', effort: 'high' }]])
  steps('moved to a pick, another agent next', { nextLead: { agentId: 'claude-code' } }, [['moved', {}]])
  it.effect('no session has it', () =>
    Effect.gen(function* () {
      const moves = makeThreadMoves(new Map())
      yield* moves.moved('t1')
      yield* moves.moveDone('t1')
      vector('moves: no session', { noSession: true }, { said: [yield* moves.holdForMove('t1')] })
    }),
  )
})
