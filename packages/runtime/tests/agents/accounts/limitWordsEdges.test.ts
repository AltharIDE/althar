import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import {
  backWords,
  capitalized,
  goneWords,
  type Limits,
  lowWords,
  noReportWords,
  outWords,
  roomWords,
  routeWords,
  whenWords,
  windowWords,
} from '../../../src/agents/accounts/limits'
import { OFF_WAITS, routedWords } from '../../../src/agents/accounts/offRoute'

const room = (over: Partial<Parameters<typeof roomWords>[0]> = {}) => ({
  agentId: 'codex',
  accountId: 'account',
  leftPercent: 3.9,
  resetsAt: null,
  kind: 'weekly' as const,
  label: null,
  ...over,
})

describe('the words a limit is said in', () => {
  it('names a window by its length and label, and says “limit” only where the name doesn’t', () => {
    assert.strictEqual(windowWords({ kind: 'other', label: null }), 'limit')
    assert.strictEqual(windowWords({ kind: 'weekly', label: 'Opus' }), 'weekly Opus limit')
    assert.strictEqual(windowWords({ kind: 'five_hour', label: null }), 'five-hour limit')
    assert.strictEqual(windowWords({ kind: 'monthly', label: 'Opus limit' }), 'monthly Opus limit')
  })

  it('keeps the whole percent left and leaves the reset out where only the room is wanted', () => {
    const later = new Date(Date.now() + 60 * 60_000).toISOString()
    assert.strictEqual(
      roomWords(room({ resetsAt: later }), Date.now()),
      `3% of its weekly limit left, until ${whenWords(later, Date.now())}`,
    )
    assert.strictEqual(roomWords(room({ resetsAt: later }), Date.now(), false), '3% of its weekly limit left')
    assert.strictEqual(roomWords(room(), Date.now()), '3% of its weekly limit left')
  })

  it('says who takes a low step over, and that a different maker has no other way to the model', () => {
    const later = new Date(Date.now() + 60 * 60_000).toISOString()
    const to = { agent: 'OpenCode', model: 'Claude Strong', ownWork: true }
    assert.strictEqual(
      lowWords({ from: 'Codex', room: room(), now: Date.now() }),
      'Codex has 3% of its weekly limit left. The step waits until Codex has room again.',
    )
    assert.strictEqual(
      lowWords({ from: 'Codex', room: room({ resetsAt: later }), now: Date.now(), step: 'settle' }),
      `Codex has 3% of its weekly limit left. The fixes wait until ${whenWords(later, Date.now())}.`,
    )
    assert.strictEqual(
      lowWords({ from: 'Codex', room: room(), now: Date.now(), step: 'review' }),
      'Codex has 3% of its weekly limit left. The review waits until Codex has room again.',
    )
    assert.strictEqual(
      lowWords({ from: 'Codex', room: room(), now: Date.now(), step: 'implement', to: { ...to, otherModel: true } }),
      'Codex has 3% of its weekly limit left. No other agent has room on that model, so Claude Strong on OpenCode, a different model, takes the work instead, with the review by the same maker.',
    )
    assert.strictEqual(
      lowWords({ from: 'Codex', room: room(), now: Date.now(), step: 'settle', to: { agent: 'OpenCode', model: null, ownWork: true } }),
      'Codex has 3% of its weekly limit left. OpenCode takes the fixes instead.',
    )
  })

  it('says when an agent is back, and what waits or stands in for it', () => {
    const now = Date.parse('2026-11-02T12:00:00')
    const later = new Date(now + 2 * 60 * 60_000).toISOString()
    assert.strictEqual(outWords({ from: 'Codex', resetsAt: null, now }), 'Codex ran out of usage.')
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: null, now, step: 'settle' }),
      'Codex ran out of usage while fixing what the review found.',
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: null, now, to: { agent: 'OpenCode', model: null, standsIn: true } }),
      'Codex ran out of usage. OpenCode takes over until Codex is back.',
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: later, now, to: { agent: 'OpenCode', model: null, standsIn: true } }),
      `Codex ran out of usage, until ${whenWords(later, now)}. OpenCode takes over until then.`,
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: later, now, waits: 'message' }),
      `Codex ran out of usage. Your message waits until ${whenWords(later, now)}.`,
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: later, now, waits: 'step', nothingFree: true }),
      `Codex ran out of usage. No other model is free: the step waits until ${whenWords(later, now)}.`,
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: later, now, step: 'review', waits: 'step' }),
      `Codex ran out of usage during the review. The review waits until ${whenWords(later, now)}.`,
    )
  })

  it('names the step a stand-in finishes as the reason the given lead is back', () => {
    assert.strictEqual(
      backWords({ given: { agent: 'Codex', model: null }, standIn: { agent: 'OpenCode', model: 'Claude' }, why: 'stall' }),
      'The step Claude on OpenCode took over is done: Codex leads again.',
    )
    assert.strictEqual(
      backWords({ given: { agent: 'Codex', model: null }, standIn: { agent: 'OpenCode', model: null } }),
      'Codex has usage again and takes over again from OpenCode.',
    )
  })

  it('says what a lead last did before it ended twice without a report, and who takes over', () => {
    assert.strictEqual(
      noReportWords({
        from: { agent: 'claude-code', model: 'claude' },
        to: { agent: 'opencode', model: 'claude' },
        step: 'review',
        did: 'Ran the tests.',
      }),
      'claude on claude-code ended twice without a report. Ran the tests. claude on opencode takes the review over.',
    )
    assert.strictEqual(
      noReportWords({ from: { agent: 'codex', model: 'gpt' }, to: { agent: 'opencode', model: 'other' }, did: null }),
      'gpt ended twice without a report. other takes the step over.',
    )
    assert.strictEqual(
      noReportWords({ from: { agent: 'aider', model: null }, to: { agent: 'opencode', model: null } }),
      'aider ended twice without a report. opencode takes the step over.',
    )
  })

  it('says where a turned-off model goes when another agent has it, and where none does', () => {
    assert.strictEqual(
      routeWords({ from: { agent: 'aider', model: null } }),
      'Its model is turned off for aider, and no other agent with room offers it.',
    )
    assert.strictEqual(
      routeWords({ from: { agent: 'opencode', model: 'large' }, to: { agent: 'codex', model: 'large' } }),
      'large is turned off for opencode: it carries on through codex.',
    )
    assert.strictEqual(
      routeWords({
        from: { agent: 'opencode', model: 'large' },
        to: { agent: 'codex', model: 'small', otherModel: true },
      }),
      'large is turned off for opencode, and no other agent with room offers it, so small on codex, a different model, takes the work over.',
    )
  })

  it('says where the work of an agent turned off goes: its model elsewhere, the next fallback, or nowhere, never a sign-in', () => {
    assert.strictEqual(
      routeWords({ from: { agent: 'OpenCode', model: 'GPT-6.2 Sol' }, to: { agent: 'Codex', model: 'GPT-6.2 Sol' }, agentOff: true }),
      'OpenCode is turned off: GPT-6.2 Sol carries on through Codex.',
    )
    assert.strictEqual(
      routeWords({
        from: { agent: 'OpenCode', model: 'Qwen4 Max' },
        to: { agent: 'Codex', model: 'GPT-6.2 Sol', otherModel: true },
        agentOff: true,
      }),
      'OpenCode is turned off, so GPT-6.2 Sol on Codex takes the work over.',
    )
    assert.strictEqual(
      routeWords({ from: { agent: 'OpenCode', model: null }, to: { agent: 'Codex', model: null }, agentOff: true }),
      'OpenCode is turned off, so Codex takes the work over.',
    )
    assert.strictEqual(
      routeWords({ from: { agent: 'OpenCode', model: 'Qwen4 Max' }, agentOff: true }),
      'OpenCode is turned off, and no other agent has room to take the work.',
    )
  })

  it('names the model an agent stopped listing, or “its model” where it had none', () => {
    assert.strictEqual(
      goneWords({ from: { agent: 'codex', model: 'gpt' }, to: { agent: 'opencode' } }),
      'codex stopped listing gpt: it carries on through opencode.',
    )
    assert.strictEqual(
      goneWords({ from: { agent: 'aider', model: null }, to: { agent: 'opencode' } }),
      'aider stopped listing its model: it carries on through opencode.',
    )
  })

  it('says a reset’s day where it is not today, naming the weekday inside a week and the date beyond it', () => {
    const now = Date.parse('2026-11-02T12:00:00')
    const time = (iso: string) => new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }).format(new Date(iso))
    const day = (iso: string, options: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(undefined, options).format(new Date(iso))
    const today = new Date(now + 60 * 60_000).toISOString()
    const thisWeek = new Date(now + 3 * 86_400_000).toISOString()
    const later = new Date(now + 20 * 86_400_000).toISOString()
    assert.strictEqual(whenWords(today, now), time(today))
    assert.strictEqual(whenWords(thisWeek, now), `${day(thisWeek, { weekday: 'long' })}, ${time(thisWeek)}`)
    assert.strictEqual(whenWords(later, now), `${day(later, { day: 'numeric', month: 'long' })}, ${time(later)}`)
    assert.strictEqual(capitalized('the review waits'), 'The review waits')
  })
})

describe('what a thread says of work routed away from an agent that can’t take it', () => {
  const names: Readonly<Record<string, string>> = { codex: 'Codex', opencode: 'OpenCode' }
  // Only its names are read: an agent's as people know it, its model as it is.
  const limits = {
    named: (agentId: string, model: string | null) => Effect.succeed({ agent: names[agentId] ?? agentId, model }),
  } as unknown as Limits['Service']
  const from = { agent: 'OpenCode', model: 'Qwen4 Max' }
  const to = { agentId: 'codex', accountId: 'work', model: 'GPT-6.2 Sol', ownWork: false }
  const said = (way: Parameters<typeof routedWords>[2]) => Effect.runSync(routedWords(limits, from, way))

  it('says why it doesn’t start where nothing can take it, and never to sign in', () => {
    assert.deepStrictEqual(said({ kind: 'off', why: 'off' }), {
      refused: `OpenCode is turned off, and no other agent has room to take the work. ${OFF_WAITS}`,
    })
    assert.deepStrictEqual(said({ kind: 'off', why: 'no_account' }), {
      refused: `OpenCode has no account here, and no other agent has room to take the work. ${OFF_WAITS}`,
    })
  })

  it('names where it went, and says nothing where it stays or nothing has its model', () => {
    assert.deepStrictEqual(said({ kind: 'elsewhere', to }), { said: 'Qwen4 Max is turned off for OpenCode: it carries on through Codex.' })
    assert.deepStrictEqual(said({ kind: 'elsewhere', to: { ...to, otherModel: true }, off: 'off' }), {
      said: 'OpenCode is turned off, so GPT-6.2 Sol on Codex takes the work over.',
    })
    assert.deepStrictEqual(said({ kind: 'elsewhere', to, off: 'no_account' }), {
      said: 'OpenCode has no account here: GPT-6.2 Sol carries on through Codex.',
    })
    assert.deepStrictEqual(said({ kind: 'here' }), {})
    assert.deepStrictEqual(said({ kind: 'none' }), {})
  })
})
