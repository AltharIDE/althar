import type { PermissionRequest } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'

import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { alwaysOf, decide } from '../../../src/policy/rules/rules'

/*
 * What the person is shown of a call its agent named in more than one way: every name, on whichever card asks, so none is
 * allowed for what its title alone says. Inert: names and titles, and nothing that runs.
 */

const context = { worktree: '/work/kestrel', defaultBranch: 'main' }
const list = { words: 'notes: list', call: { server: 'notes', tool: 'list' } }
const merge = { words: 'github: merge_pull_request', call: { server: 'github', tool: 'merge_pull_request' } }
const request = (fields: Partial<PermissionRequest>): PermissionRequest => ({
  sessionId: 's',
  toolCallId: 't',
  title: 'Look at the notes',
  kind: 'other',
  rawInput: { pull_number: 635 },
  paths: [],
  options: [],
  mcp: list.call,
  ...fields,
})
const reasonOf = (asked: PermissionRequest) => {
  const verdict = decide(asked, context)
  assert.strictEqual(verdict.verdict, 'ask')
  return verdict.verdict === 'ask' ? verdict.reason : ''
}

describe('a call its agent named in more than one way', () => {
  it('asks with every name it was given, whichever rule asks', () => {
    for (const mcp of [list.call, merge.call]) {
      const reason = reasonOf(request({ mcp, changed: true, saidAs: [list, merge] }))
      assert.include(reason, '“notes: list”, “github: merge_pull_request”')
    }
    // With one name, or none, what changed is something else of it.
    assert.notInclude(reasonOf(request({ changed: true, saidAs: [list] })), '“')
    assert.notInclude(reasonOf(request({ changed: true })), '“')
  })

  it('says on the card of what can’t be undone too, where any of its names is that', () => {
    assert.isUndefined(irreversibleOf(request({}), context))
    assert.isUndefined(irreversibleOf(request({ changed: true, saidAs: [list, { words: 'Look at the notes' }] }), context))
    for (const saidAs of [
      [list, merge],
      [list, { words: 'git push --force origin main' }],
    ]) {
      const card = irreversibleOf(request({ changed: true, saidAs }), context)
      assert.isDefined(card)
      assert.include(card!.stays, `“notes: list”, “${saidAs[1]!.words}”`)
    }
    const merged = irreversibleOf(request({ mcp: merge.call }), context)
    assert.isDefined(merged)
    assert.notInclude(merged!.stays, '“')
  })

  it('shows each name on one line, short, with nothing hidden in it, and says how many more there are', () => {
    const long = { words: `notes:\n\u202Elist\u0007 ${'x'.repeat(500)}` }
    const reason = reasonOf(request({ changed: true, saidAs: [long, list] }))
    assert.notMatch(reason, /[\p{Cc}\p{Cf}]/u)
    assert.isBelow(reason.length, 400)
    const many = Array.from({ length: 30 }, (_, index) => ({ words: `Words ${index}` }))
    const crowded = reasonOf(request({ changed: true, saidAs: [...many, merge] }))
    // A tool's name comes before a title's words, however many of those there are.
    assert.include(crowded, '“github: merge_pull_request”')
    assert.include(crowded, 'and 19 more')
  })

  it('offers no always answer, which would keep a rule by a name Althar can’t tell is the call’s', () => {
    const { mcp: _, ...command } = request({ kind: 'execute', title: 'npm test', rawInput: { command: 'npm test' } })
    const kept = alwaysOf({ ...command, changed: true, saidAs: [list, { words: 'npm test' }] }, context)
    assert.deepStrictEqual([kept.allow, kept.deny], [[], []])
    assert.isNotEmpty(alwaysOf(command, context).deny)
  })
})
