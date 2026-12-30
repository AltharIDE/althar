import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import {
  agentsTurnedOff,
  changesOf,
  defaultEfforts,
  inWords,
  letsInEveryAccount,
  modelsTurnedOff,
  onlyAccounts,
  said,
  seen,
  type Names,
} from '../../../src/coordinator/tools/settingWords'
import { seeded } from '../../kit/git/vectors/hostile'

/*
 * An agent's change to a setting as its line says it, kept for the Rust to say it the same
 * (apps/runtime/crates/coordinator/src/settings/words.rs).
 */

const { below, pick } = seeded(20_261_231)

const names: Names = { agent: (id) => `Agent ${id}`, model: (agent, model) => `${agent} ${model}`, accounts: () => ['a', 'b'] }

const WORDS = ['', 'a', 'force-push', 'delete-branch', 'npm publish', ' ', 'é', 'é'.repeat(61), 'y'.repeat(61), 'y'.repeat(60), 'a, b', '1']
const KEYS = ['app', 'codex', 'codex/luna', 'opencode/anthropic/model', 'plain', '/x', 'copy', 'commands']

const some = <T>(make: () => T): ReadonlyArray<T> => Array.from({ length: below(4) }, make)
const rule = () => ({
  pattern: pick(WORDS),
  decision: pick(['allow', 'ask', 'never']),
  ...(below(2) === 0 ? {} : { match: pick(['exact', 'prefix']) }),
})
const plain = (): unknown => pick<unknown>([true, false, null, 0, 3, 25, 1.5, pick(WORDS), pick(WORDS)])
const value = (depth: number): unknown => {
  const kind = below(depth === 0 ? 2 : 6)
  if (kind < 2) return plain()
  if (kind === 2) return some(() => pick(WORDS))
  if (kind === 3) return some(rule)
  if (kind === 4) return some(() => value(depth - 1))
  return Object.fromEntries(some(() => [pick(KEYS), value(depth - 1)]))
}
/** Often the same as before but for a little, as a change to a setting is. */
const after = (before: unknown): unknown => {
  if (Array.isArray(before) && below(3) > 0) return [...before.filter(() => below(3) > 0), ...some(() => pick(WORDS))]
  if (typeof before === 'object' && before !== null && !Array.isArray(before) && below(4) > 0)
    return Object.fromEntries([
      ...Object.entries(before).flatMap(([key, one]) => (below(4) === 0 ? [] : [[key, below(2) === 0 ? one : after(one)]])),
      ...some(() => [pick(KEYS), value(1)]),
    ])
  return value(2)
}
const lists = () => Object.fromEntries(some(() => [pick(KEYS), some(() => pick(WORDS))]))

describe('a setting’s change in words, held for the Rust', () => {
  const kept = vectors(new URL('../../../../../apps/runtime/crates/coordinator/tests/vectors/settingWords.json', import.meta.url))
  afterAll(() => kept.kept())

  it('says each', () => {
    for (let at = 1; at <= 300; at++) {
      const before = value(2)
      const now = after(before)
      const whole = below(2) === 0
      kept.vector(`changes ${at}`, { of: 'changes', before, after: now, whole }, changesOf('Setting', before, now, whole))
      kept.vector(`value ${at}`, { of: 'value', after: now }, inWords(now))
    }
    for (let at = 1; at <= 60; at++) {
      const [before, now] = [lists(), below(8) === 0 ? null : lists()]
      kept.vector(`models ${at}`, { of: 'models', before, after: now }, modelsTurnedOff(before, now, names))
      const [off, still] = [some(() => pick(KEYS)), some(() => pick(KEYS))]
      kept.vector(`agents ${at}`, { of: 'agents', before: off, after: still }, agentsTurnedOff(off, still, names))
      const accounts = () => pick([null, Object.fromEntries(some(() => [pick(KEYS), some(() => pick(['a', 'b', 'gone', 'away']))]))])
      const [had, has] = [accounts(), accounts()]
      kept.vector(
        `accounts ${at}`,
        { of: 'accounts', before: had, after: has, every: letsInEveryAccount(had, has, names) },
        onlyAccounts('Setting')(had, has, names),
      )
      const efforts = () => Object.fromEntries(some(() => [pick(KEYS), pick(['low', 'high', null, 'y'.repeat(70)])]))
      const [was, is] = [efforts(), efforts()]
      kept.vector(`efforts ${at}`, { of: 'efforts', before: was, after: is }, defaultEfforts(was, is, names))
    }
    const UNSEEN = [
      '\n',
      '\t',
      '\r',
      '\u0000',
      '\u00a0',
      '\u200b',
      '\u202e',
      '\u2028',
      '\u2066',
      '\ufeff',
      '\u{e0041}',
      '\u3000',
      '\u3164',
      '“',
    ]
    for (let at = 1; at <= 40; at++) {
      const text = some(() => `${pick(WORDS).slice(0, 8)}${pick(UNSEEN)}`).join('')
      kept.vector(`seen ${at}`, { of: 'seen', after: text }, seen(text))
    }
    for (const count of [0, 1, 2, 8, 9, 30]) {
      const lines = Array.from({ length: count }, (_, line) => `line ${line}`)
      kept.vector(`said ${count}`, { of: 'said', after: lines }, said(lines))
    }
  })
})
