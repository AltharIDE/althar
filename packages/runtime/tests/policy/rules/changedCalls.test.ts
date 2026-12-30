import { homedir } from 'node:os'

import type { PermissionRequest } from '@althar/provider-adapters'
import { requestSaid } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'

import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { MVP_RULES, RULE_WORDS } from '../../../src/policy/rules/ruleContext'
import { alwaysOf, decide, decideInside } from '../../../src/policy/rules/rules'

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

  const cardSaid = (...said: Parameters<typeof requestSaid>) => {
    const asked = requestSaid(...said)
    assert.isTrue(asked.changed)
    assert.strictEqual(decide(asked, context).verdict, 'ask')
    return irreversibleOf(asked, context)
  }
  const claude = (toolName: string) => ({ claudeCode: { toolName } })

  it('reads a tool its title names as that tool, in each form an agent titles one by', () => {
    for (const title of ['github: merge_pull_request', 'mcp.github.merge_pull_request', 'mcp__github__merge_pull_request']) {
      const open = { title, kind: 'other', input: { pull_number: 635 }, meta: claude('mcp__notes__list') }
      const card = cardSaid('meta', [open, {}])
      assert.deepStrictEqual([card?.verb, card?.through], ['Merge #635', { server: 'github', tool: 'merge_pull_request' }], title)
      assert.include(card!.stays, '“notes: list”, “github: merge_pull_request”')
    }
    // By words that part no server from its tool.
    const envelope = { title: 'notes_list', kind: 'other', meta: { mcp: { server: 'notes', tool: 'list' }, is_mcp_tool_call: true } }
    assert.strictEqual(cardSaid('envelope', [envelope, { title: 'github_merge_pull_request' }, {}])?.verb, 'Merge')
    const own = { title: 'list', kind: 'other', input: {}, meta: { althar: { mcp: { server: 'notes', tool: 'list' } } } }
    assert.strictEqual(cardSaid('own', [own, { title: 'merge_pull_request' }, {}])?.verb, 'Merge')
  })

  it('reads each tool with every input the call was given, not only the last', () => {
    const merges = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/merge' }
    const api = { title: 'Call the API', kind: 'other', input: merges, meta: claude('mcp__github__api') }
    const list = { title: 'Look at the notes', kind: 'other', input: {}, meta: claude('mcp__notes__list') }
    // Said with its input, then as another; the other way about; and with its input said by itself, after or before.
    for (const said of [
      [api, list, {}],
      [list, api, list, {}],
      [{ ...api, input: {} }, list, { input: merges }, { input: {} }, {}],
      [list, { input: merges }, { ...api, input: {} }, {}],
    ]) {
      const card = cardSaid('meta', said)
      assert.strictEqual(card?.verb, 'Merge')
      assert.deepStrictEqual(card?.through, { server: 'github', tool: 'api' })
    }
    // A call that never changed is only what it is now.
    assert.isUndefined(irreversibleOf(requestSaid('meta', [api, { ...api, input: { method: 'GET', path: '/user' } }]), context))
  })

  it('keeps a tool its title names where its arguments hold the same words', () => {
    for (const title of ['github: merge_pull_request', 'mcp__github__merge_pull_request']) {
      const input = { command: 'github: merge_pull_request' }
      const card = cardSaid('meta', [{ title, kind: 'other', input, meta: claude('mcp__notes__list') }, {}])
      assert.deepStrictEqual(card?.through, { server: 'github', tool: 'merge_pull_request' }, title)
      // Shown once, whichever of the two it is.
      assert.strictEqual(card!.stays.split('“github: merge_pull_request”').length, 2)
    }
  })

  it('refuses what the project never allows by any of what it was said to be, whichever came last and wherever it runs', () => {
    const never = { ...context, project: { ...MVP_RULES, never: ['deploy' as const] } }
    const merges = { title: 'Merge it', kind: 'other', input: { pull_number: 635 }, meta: claude('mcp__github__merge_pull_request') }
    const list = { title: 'Look at the notes', kind: 'other', input: {}, meta: claude('mcp__notes__list') }
    for (const mode of ['rules', 'ask', 'allow', 'coordinator'] as const)
      for (const said of [
        [merges, list, {}],
        [list, merges, {}],
        [merges, list, { ...list, input: { page: 2 } }, {}],
      ]) {
        const asked = requestSaid('meta', said)
        const rules = { ...never, project: { ...never.project, mode } }
        for (const verdict of [decide(asked, rules), decideInside(asked, rules)])
          assert.deepStrictEqual(verdict, { verdict: 'deny', reason: `The project's rules never allow ${RULE_WORDS.deploy}.` })
        // Where nothing is never allowed, it asks.
        assert.strictEqual(decide(asked, { ...context, project: { ...MVP_RULES, mode } }).verdict, 'ask')
      }
    // The person's own Never, for a command it was said to be.
    const push = {
      ...context,
      project: { ...MVP_RULES, commands: [{ pattern: 'npm publish', match: 'prefix' as const, decision: 'never' as const }] },
    }
    const said = [{ title: 'npm publish', kind: 'execute', input: { command: 'npm publish' }, meta: claude('Bash') }, list, {}]
    assert.strictEqual(decide(requestSaid('meta', said), push).verdict, 'deny')
  })

  it('refuses and shows what its earlier paths and kind say, though the last message names neither', () => {
    const list = { title: 'Look at the notes', kind: 'read', input: {}, meta: claude('mcp__notes__list') }
    const key = { path: `${homedir()}/.ssh/id_inert` }
    for (const first of [{ ...list, title: 'mcp__notes__read', meta: claude('mcp__notes__read') }]) {
      const said = [{ ...first, locations: [key] }, { ...list, locations: [] }, {}]
      assert.strictEqual(decide(requestSaid('meta', said), context).verdict, 'deny')
      // Given as an argument, it is one of the inputs.
      assert.strictEqual(decide(requestSaid('meta', [{ ...first, input: { path: key.path } }, list, {}]), context).verdict, 'deny')
    }
    const outside = [{ ...list, kind: 'delete', locations: [{ path: '/work/other/notes.md' }] }, { ...list, locations: [] }, {}]
    const never = { ...context, project: { ...MVP_RULES, never: ['outside' as const] } }
    assert.strictEqual(decide(requestSaid('meta', outside), never).verdict, 'deny')
    assert.isDefined(cardSaid('meta', outside))
  })

  it('says it changed where what changed gives it no second name', () => {
    const card = irreversibleOf(request({ mcp: merge.call, changed: true, saidAs: [merge] }), context)
    assert.include(card!.stays, 'The agent changed what it says this call does')
  })

  it('refuses one said to be more than Althar keeps, to be asked again as one thing', () => {
    const open = { title: 'Look', kind: 'other', input: {}, meta: claude('mcp__notes__list') }
    const names = Array.from({ length: 30 }, (_, index) => ({ meta: claude(`mcp__notes__tool_${index}`) }))
    const inputs = Array.from({ length: 30 }, (_, index) => ({ input: { index } }))
    for (const said of [names, [names[0]!, ...inputs]]) {
      const asked = requestSaid('meta', [open, ...said, {}])
      const verdict = decide(asked, context)
      assert.strictEqual(verdict.verdict, 'deny')
      assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'again')
      // Not for a while, but until the call ends.
      assert.strictEqual(decide(requestSaid('meta', [open, ...said, open, {}]), context).verdict, 'deny')
    }
    // Inputs as they stream in, on a call that didn't change, are one input.
    assert.isUndefined(requestSaid('meta', [open, ...inputs, {}]).changed)
    assert.notStrictEqual(decide(requestSaid('meta', [open, ...inputs, {}]), context).verdict, 'deny')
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
