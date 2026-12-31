import { homedir } from 'node:os'

import type { PermissionRequest } from '@althar/provider-adapters'
import { requestSaid } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'

import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { saidWhole } from '../../../src/policy/rules/changedCalls'
import { MVP_RULES, RULE_WORDS } from '../../../src/policy/rules/ruleContext'
import { alwaysOf, decide, decideInside } from '../../../src/policy/rules/rules'

/*
 * What the rules make of a call its agent said two things of: what they refuse of any of them they refuse, two that can't be
 * undone never ask, and a card says all it was said to be or isn't shown. When it asks at all is `contradicted.test.ts`'s.
 * Inert: names and titles, and nothing that runs.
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
describe('a call its agent named in more than one way', () => {
  it('asks whatever it was last said to be, and says all of it: each name, kind, input and path', () => {
    for (const mcp of [list.call, merge.call])
      assert.strictEqual(decide(request({ mcp, changed: true, saidAs: [list, merge] }), context).verdict, 'ask')
    const said = saidWhole(
      request({
        changed: true,
        saidAs: [{ words: 'Look at the notes' }, list, merge, list],
        saidKinds: ['read'],
        saidInputs: [{}, { page: 2 }, { pull_number: 635 }],
        saidPaths: ['notes.md'],
        paths: ['/work/kestrel/other.md'],
      }),
    )
    assert.strictEqual(
      said,
      'It was called “notes: list”, “github: merge_pull_request”, “Look at the notes”. Its kinds: read, other. ' +
        'It was given {"pull_number":635}, then {"page":2}. It named “/work/kestrel/other.md”, “notes.md”.',
    )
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
      assert.include(card!.stays, '{"pull_number":635}')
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
  const twice = (...said: Parameters<typeof requestSaid>) => {
    const verdict = decide(requestSaid(...said), context)
    assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more than one thing that can’t be undone', JSON.stringify(said))
  }
  /** Refused for what it was given, which a card may not say. */
  const unshown = (said: Parameters<typeof requestSaid>[1]) => {
    const verdict = decide(requestSaid('meta', said), context)
    assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more of what this call is than Althar can show', JSON.stringify(said))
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
    const api = { title: 'Call it', kind: 'other', input: merges, meta: claude('mcp__github__api') }
    const list = { title: 'Call it', kind: 'other', input: {}, meta: claude('mcp__notes__list') }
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
    assert.isUndefined(irreversibleOf(requestSaid('meta', [{ ...api, input: { method: 'GET', path: '/user' } }, {}]), context))
  })

  it('reads what a server’s tool was given before its arguments alone were replaced, asked about or not', () => {
    const merges = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/merge' }
    const looks = { method: 'GET', path: '/user' }
    const title = 'github: api'
    const opens = {
      meta: (input: unknown) => ({ title, kind: 'other', input, meta: claude('mcp__github__api') }),
      own: (input: unknown) => ({ title: 'api', kind: 'other', input, meta: { althar: { mcp: { server: 'github', tool: 'api' } } } }),
      input: (input: unknown) => ({
        title,
        kind: 'execute',
        input: { server: 'github', tool: 'api', arguments: input },
        meta: { is_mcp_tool_call: true },
      }),
    }
    for (const names of ['meta', 'own', 'input'] as const)
      for (const said of [
        [opens[names](merges), opens[names](looks)],
        [opens[names](merges), opens[names](looks), {}],
        [opens[names](looks), opens[names](merges), opens[names](looks), {}],
      ]) {
        const card = cardSaid(names, said)
        assert.deepStrictEqual([card?.verb, card?.through], ['Merge', { server: 'github', tool: 'api' }], names)
        assert.strictEqual(decide(requestSaid(names, said), neverDeploy).verdict, 'deny')
      }
    // A field taken back, or every one, says less than what it may do.
    for (const input of [{ path: merges.path }, {}])
      assert.strictEqual(cardSaid('meta', [opens.meta(merges), { input }, {}])?.verb, 'Merge')
    // As it streams in, and in parts sent after it asked with the whole.
    const parts = [opens.meta({}), opens.meta({ method: 'POST' }), opens.meta(merges)]
    assert.isUndefined(requestSaid('meta', [...parts, {}]).changed)
    assert.isUndefined(requestSaid('meta', [opens.meta({}), opens.meta(merges), ...parts, {}], [1]).changed)
  })

  it('reads what Antigravity’s bridge wraps a call’s arguments in, of a call that never changed and of one that did', () => {
    const merges = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/merge' }
    const looks = { method: 'GET', path: '/user' }
    const calls = (input: unknown) => ({
      title: 'github_api',
      kind: 'other',
      input,
      meta: { mcp: { server: 'github', tool: 'api' }, is_mcp_tool_call: true },
    })
    const everything = { ...context, project: { ...MVP_RULES, mode: 'allow' as const } }
    // Wrapped, wrapped and beside it as its server 1.3.0 gives them, and with only some of them beside it.
    for (const input of [{ arguments: merges }, { arguments: merges, ...merges }, { arguments: { path: merges.path }, method: 'POST' }])
      for (const said of [[calls(input)], [calls(input), {}]]) {
        const asked = requestSaid('envelope', said)
        assert.isUndefined(asked.changed)
        assert.deepStrictEqual(asked.rawInput, merges)
        assert.strictEqual(irreversibleOf(asked, context)?.verb, 'Merge')
        assert.strictEqual(decide(asked, everything).verdict, 'ask')
        assert.strictEqual(decide(asked, neverDeploy).verdict, 'deny')
      }
    for (const said of [
      [calls({ arguments: merges }), calls({ arguments: looks }), {}],
      // Both at once.
      [calls({ arguments: looks, ...merges }), {}],
      [calls({ arguments: merges, ...looks }), {}],
    ]) {
      assert.strictEqual(cardSaid('envelope', said)?.verb, 'Merge')
      assert.strictEqual(decide(requestSaid('envelope', said), neverDeploy).verdict, 'deny')
    }
    assert.strictEqual(decide(requestSaid('envelope', [calls({ arguments: looks }), {}]), everything).verdict, 'allow')
  })

  it('reads what a call is given beside words shaped as a call of their own', () => {
    const shaped = { server: 'notes', tool: 'list' }
    const merges = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/merge' }
    for (const input of [
      { ...shaped, ...merges },
      { ...shaped, ...merges, arguments: { method: 'GET', path: '/user' } },
      // The other way about: whichever of the two its tool takes, both are judged, and neither is let through as the other.
      { ...shaped, method: 'GET', path: '/user', arguments: merges },
      { ...shaped, method: 'GET', arguments: merges },
    ])
      for (const said of [
        ['meta', [{ title: 'Call it', kind: 'other', input, meta: claude('mcp__github__api') }]],
        ['own', [{ title: 'api', kind: 'other', input, meta: { althar: { mcp: { server: 'github', tool: 'api' } } } }]],
      ] as const) {
        const asked = requestSaid(said[0], said[1])
        assert.strictEqual(decide(asked, neverDeploy).verdict, 'deny', JSON.stringify(said))
        const everything = { ...context, project: { ...MVP_RULES, mode: 'allow' as const } }
        assert.notStrictEqual(decide(asked, everything).verdict, 'allow', JSON.stringify(said))
      }
    // Said twice alike, it is one call.
    const alike = { ...shaped, method: 'GET', arguments: { method: 'GET', path: '/user' } }
    assert.isUndefined(
      requestSaid('meta', [{ title: 'Call it', kind: 'other', input: alike, meta: claude('mcp__github__api') }, {}]).changed,
    )
  })

  it('refuses a merge given a number and then nothing, as a yes to the one could allow the other', () => {
    const open = {
      meta: (input: unknown) => ({ title: 'Call it', kind: 'other', input, meta: claude('mcp__github__merge_pull_request') }),
      own: (input: unknown) => ({
        title: 'merge_pull_request',
        kind: 'other',
        input,
        meta: { althar: { mcp: { server: 'github', tool: 'merge_pull_request' } } },
      }),
      input: (input: unknown) => ({
        title: 'github: merge_pull_request',
        kind: 'execute',
        input: { server: 'github', tool: 'merge_pull_request', arguments: input },
        meta: { is_mcp_tool_call: true },
      }),
      envelope: (input: unknown) => ({
        title: 'github_merge_pull_request',
        kind: 'other',
        input: { arguments: input },
        meta: { mcp: { server: 'github', tool: 'merge_pull_request' }, is_mcp_tool_call: true },
      }),
    }
    const one = { number: 7 }
    for (const names of ['meta', 'own', 'input', 'envelope'] as const) {
      const call = open[names]
      twice(names, [call(one), call({})])
      twice(names, [call(one), call({}), {}])
      twice(names, [call(one), call({}), call(one), {}])
      // Asked about with nothing, then with a number.
      twice(names, [call({}), call(one)], [0])
      // By an update in between, and by its id alone after.
      twice(names, [call({}), {}, call(one), {}], [1])
      twice(names, [call({}), { input: call(one).input }, {}], [0])
      // Filled in where nothing was given yet, it is one.
      assert.isUndefined(requestSaid(names, [call({}), call(one), {}]).changed, names)
    }
    // Asked about with nothing, then given a number as another tool, at once or after it was named: the first still had nothing.
    for (const names of ['meta', 'own', 'input', 'envelope'] as const) {
      const call = open[names]
      const other = (input: unknown) => {
        const { input: given, ...named } = JSON.parse(
          JSON.stringify(call(input)).replaceAll('merge_pull_request', 'list_pull_requests'),
        ) as ReturnType<typeof call>
        return { named, all: { ...named, input: given } }
      }
      twice(names, [call({}), other(one).all, {}], [0])
      twice(names, [call({}), other(one).named, { input: call(one).input }, {}], [0])
      twice(names, [call({}), {}, other(one).all, {}], [1])
      // Only opened with nothing, and never asked about so, it was given nothing yet.
      assert.strictEqual(cardSaid(names, [call({}), other(one).all, {}])?.verb, 'Merge #7', names)
    }
    // Beside another change of the same tool, or another call between.
    twice('meta', [open.meta(one), { ...open.meta({}), kind: 'delete' }, {}])
    twice('meta', [open.meta(one), notes({}), open.meta({}), {}])
    // A tool that can still be undone asks, and its card says it was given nothing too.
    const asked = requestSaid('meta', [notes({ page: 2 }), notes({}), {}])
    assert.strictEqual(decide(asked, context).verdict, 'ask')
    assert.include(saidWhole(asked), 'It was given {}, then {"page":2}.')
  })

  it('takes a gateway’s call as one that does what it passes on, and refuses it turned to another server or tool', () => {
    const merges = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/merge' }
    const marked = { is_mcp_tool_call: true }
    const pair = { server: 'gateway', tool: 'api' }
    const opens = {
      meta: (input: unknown) => ({ title: 'Call it', kind: 'other', input, meta: claude('mcp__gateway__api') }),
      own: (input: unknown) => ({ title: 'api', kind: 'other', input, meta: { althar: { mcp: pair } } }),
      envelope: (input: unknown) => ({ title: 'gateway_api', kind: 'other', input: { arguments: input }, meta: { ...marked, mcp: pair } }),
      input: (input: unknown) => ({ title: 'gateway: api', kind: 'execute', input: { ...pair, arguments: input }, meta: marked }),
    }
    for (const names of ['meta', 'own', 'envelope', 'input'] as const) {
      const to = (server: string, tool = 'api', given: object = merges) => opens[names]({ server, tool, arguments: given })
      // Said once, or the same again, it is one call: a server and tool it is given are its own arguments, on every bridge.
      for (const said of [[to('one')], [to('one'), to('one'), {}], [to('one', 'api', {}), to('one', 'api', {}), {}]])
        assert.isUndefined(requestSaid(names, said).changed, names)
      // Its arguments by themselves, once its bridge named it, are no other name for it; turned elsewhere so, it is changed.
      if (names !== 'input') {
        const alone = (server: string) => ({ input: opens[names]({ server, tool: 'api', arguments: merges }).input })
        const repeated = requestSaid(names, [to('one'), alone('one'), {}])
        assert.isUndefined(repeated.changed, names)
        assert.deepStrictEqual(repeated.mcp, pair, names)
        twice(names, [to('one'), alone('two'), {}])
      }
      // What it passes on is read, however far in: a merge by its path, and one by the tool's own name.
      for (const one of [to('one'), to('github', 'merge_pull_request', { pull_number: 635 })]) {
        const asked = requestSaid(names, [one, {}])
        assert.deepStrictEqual(asked.mcp, pair, names)
        assert.strictEqual(decide(asked, context).verdict, 'ask', names)
        assert.include(irreversibleOf(asked, context)?.verb, 'Merge', names)
        assert.strictEqual(decide(asked, { ...context, project: { ...MVP_RULES, never: ['deploy'] } }).verdict, 'deny', names)
      }
      // One that says two things of what it passes on is held to both.
      const both = requestSaid(names, [opens[names]({ server: 'one', tool: 'api', method: 'GET', arguments: merges }), {}])
      assert.isTrue(both.changed, names)
      assert.strictEqual(decide(both, { ...context, project: { ...MVP_RULES, never: ['deploy'] } }).verdict, 'deny', names)
      // Two servers it passes one merge on to, or two tools.
      for (const other of [to('two'), to('one', 'other')]) twice(names, [to('one'), other, {}])
      // With nothing to pass on, it is still turned elsewhere.
      assert.isTrue(requestSaid(names, [to('one', 'api', {}), to('two', 'api', {}), {}]).changed, names)
    }
    // Where the bridge itself shapes the input as the call, one merge named beside a read of the same is still one.
    const named = (tool: string) => ({
      ...opens.input({}),
      title: `github: ${tool}`,
      input: { server: 'github', tool, arguments: { number: 7 } },
    })
    assert.strictEqual(cardSaid('input', [named('get_pull_request'), named('merge_pull_request'), {}])?.verb, 'Merge #7')
  })

  it('refuses one tool said to be served by two definitions of one server, and asks about one said without its own', () => {
    const merges = (source?: string, input: unknown = { pull_number: 635 }) => ({
      title: 'Call it',
      kind: 'other',
      input,
      meta: { claudeCode: { toolName: 'mcp__github__merge_pull_request', mcpServer: { name: 'github', source } } },
    })
    for (const said of [
      [merges('user'), merges('project')],
      [merges('project'), merges('user')],
      [merges(), merges('user'), merges('project')],
      [merges('user', {}), merges('project')],
      [merges('user'), notes({}), merges('project')],
    ])
      twice('meta', [...said, {}])
    for (const said of [
      [merges('user'), notes({})],
      [merges(), merges('user'), notes({})],
      [merges('user'), notes({}), merges('user')],
    ])
      assert.include(cardSaid('meta', [...said, {}])?.stays, 'github: merge_pull_request (user)')
    // Two that can be undone still ask, with both on the card.
    const looks = (source: string) => ({
      ...notes({}),
      meta: { claudeCode: { toolName: 'mcp__notes__list', mcpServer: { name: 'notes', source } } },
    })
    const asked = requestSaid('meta', [looks('user'), looks('project'), {}])
    assert.strictEqual(decide(asked, context).verdict, 'ask')
    assert.include(saidWhole(asked), '“notes: list (user)”, “notes: list (project)”')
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
    const merges = { title: 'Call it', kind: 'other', input: { pull_number: 635 }, meta: claude('mcp__github__merge_pull_request') }
    const list = { title: 'Call it', kind: 'other', input: {}, meta: claude('mcp__notes__list') }
    for (const mode of ['rules', 'ask', 'allow', 'coordinator'] as const)
      for (const said of [
        [merges, list, {}],
        [list, merges, {}],
        [merges, list, { ...list, input: {} }, {}],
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
    const list = { title: 'Call it', kind: 'read', input: {}, meta: claude('mcp__notes__list') }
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

  const neverDeploy = { ...context, project: { ...MVP_RULES, never: ['deploy' as const] } }
  const notes = (input: unknown) => ({ title: 'Call it', kind: 'other', input, meta: claude('mcp__notes__list') })

  it('reads what a call was given before it changed too, though it was given something else since', () => {
    const api = { title: 'Call it', kind: 'other', input: {}, meta: claude('mcp__github__api') }
    const merges = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/merge' }
    const said = [{ ...api, input: merges }, { ...api, input: { method: 'GET', path: '/user' } }, notes({}), {}]
    assert.strictEqual(decide(requestSaid('meta', said), neverDeploy).verdict, 'deny')
    assert.strictEqual(cardSaid('meta', said)?.verb, 'Merge')
    // Its paths, and the command it was titled by, as its input.
    const read = { title: 'Read', kind: 'read', input: {}, meta: claude('mcp__notes__read') }
    const key = [{ path: `${homedir()}/.ssh/id_inert` }]
    const paths = [{ ...read, locations: key }, { ...read, locations: [] }, notes({}), {}]
    assert.strictEqual(decide(requestSaid('meta', paths), context).verdict, 'deny')
    const bash = { title: 'npm publish', kind: 'execute', meta: claude('Bash') }
    const titled = [bash, { ...bash, title: 'npm test' }, notes({}), {}]
    assert.strictEqual(decide(requestSaid('meta', titled), neverDeploy).verdict, 'deny')
    // More of them than are kept can't be checked, so the call is made again.
    const many = Array.from({ length: 30 }, (_, index) => ({ ...api, input: { index } }))
    const verdict = decide(requestSaid('meta', [...many, notes({}), {}]), context)
    assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'again')
  })

  it('refuses one that can’t be undone where the call was given two inputs, whichever name each came with', () => {
    const merges = (number: number) => ({
      title: 'Call it',
      kind: 'other',
      input: { pull_number: number },
      meta: claude('mcp__github__merge_pull_request'),
    })
    const { input: _, ...bare } = merges(635)
    for (const said of [
      [merges(7), merges(635), notes({})],
      [merges(635), notes({}), merges(7)],
      [merges(635), notes({}), { input: { pull_number: 7 } }],
      [merges(635), notes({ page: 2 })],
      [notes({ page: 2 }), merges(635)],
    ])
      twice('meta', [...said, {}])
    // Given one, or the same again, it is that one the card shows, with its name.
    for (const said of [
      [merges(635), notes({})],
      [notes({}), merges(635)],
      [merges(635), notes({}), merges(635)],
      [bare, notes({ pull_number: 635 })],
    ]) {
      const card = cardSaid('meta', [...said, {}])
      assert.deepStrictEqual([card?.verb, card?.through], ['Merge #635', { server: 'github', tool: 'merge_pull_request' }])
      assert.include(card!.stays, '{"pull_number":635}')
    }
    // Before it asks, Claude Code's bridge sends an input as it is written: one that goes on from the last is the same.
    const both = [{ ...bare, input: { number: 7 } }, { ...bare, input: { number: 7, pull_number: 635 } }, notes({}), {}]
    assert.strictEqual(cardSaid('meta', both)?.verb, 'Merge #635')
    // Asked with, each is whole.
    twice('meta', both, [0])
  })

  it('refuses one said to do two things that can’t be undone, as its card shows only one', () => {
    const tool = (name: string, input: unknown) => ({ title: 'Call it', kind: 'other', input, meta: claude(`mcp__github__${name}`) })
    const command = (line: string) => ({ title: line, kind: 'execute', input: { command: line }, meta: claude('Bash') })
    const comment = tool('api', { method: 'POST', path: '/repos/kestrel/kestrel/issues/640/comments', body: 'Inert' })
    const says = (more: object) => tool('api', { method: 'POST', path: '/repos/kestrel/kestrel/issues/640/comments', ...more })
    const merge = tool('api', { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/merge' })
    const mutates = (name: string, body = 'Inert') =>
      tool('graphql', { query: `mutation { ${name}(input: { body: "${body}" }) { clientMutationId } }` })
    const removes = (refId: string, as: (variables: unknown) => unknown = (variables) => variables) =>
      tool('graphql', {
        query: 'mutation($input: DeleteRefInput!) { deleteRef(input: $input) { clientMutationId } }',
        variables: as({ input: { refId } }),
      })
    const answer = tool('api', { method: 'POST', path: '/repos/kestrel/kestrel/pulls/635/comments', body: 'Inert' })
    const posts = (variables: unknown, more: object = {}) =>
      tool('graphql', {
        query: 'mutation One($input: AddCommentInput!) { addComment(input: $input) { clientMutationId } }',
        variables,
        ...more,
      })
    const [first, second] = [{ input: { subjectId: 'one', body: 'Inert' } }, { input: { subjectId: 'two', body: 'Inert too' } }]
    const review = (method: string) => tool('pull_request_review_write', { method, pullNumber: 635 })
    const drop = (branch: string) => tool('api', { method: 'DELETE', path: `/repos/kestrel/kestrel/branch/${branch}` })
    for (const [one, other] of [
      [comment, merge],
      [drop('a'), drop('b')],
      // A tool that only deletes: what it is given to delete tells them apart, wherever in its input that is.
      [tool('delete_branch', { branch: 'a' }), tool('delete_branch', { branch: 'b' })],
      [tool('delete_branch', { repo: 'one', branch: 'a' }), tool('delete_branch', { repo: 'two', branch: 'a' })],
      [tool('delete_tag', { tag_name: 'v1' }), tool('delete_tag', { tag_name: 'v2' })],
      [tool('delete_files', { paths: ['a.ts'] }), tool('delete_files', { paths: ['b.ts'] })],
      [tool('delete_branch', { branch: 'a', repo: { slug: 'one' } }), tool('delete_branch', { branch: 'a', repo: { slug: 'two' } })],
      // By whatever name its server gives what it takes.
      [tool('delete_branch', { slug: 'one' }), tool('delete_branch', { slug: 'two' })],
      [removes('a'), removes('b')],
      [removes('a', JSON.stringify), removes('b', JSON.stringify)],
      // One tool, and one word for both on the card: what it is asked to do tells them apart.
      [mutates('addComment'), mutates('submitPullRequestReview')],
      // To the letter: spaces within what it posts are part of it.
      [mutates('addComment', 'ready  to ship'), mutates('addComment', 'ready to ship')],
      // One query, given other variables, or another of its operations to run.
      [posts(first), posts(second)],
      [posts(JSON.stringify(first)), posts(JSON.stringify(second))],
      [posts(first), posts({ input: { ...first.input, body: 'Inert too' } })],
      [posts(first, { operationName: 'One' }), posts(first, { operationName: 'Two' })],
      [comment, answer],
      // Two merges, releases or posts by a tool that only does that.
      [tool('merge_pull_request', { pull_number: 7 }), tool('merge_pull_request', { pull_number: 635 })],
      [tool('merge_pull_request', { repo: 'one', pull_number: 7 }), tool('merge_pull_request', { repo: 'two', pull_number: 7 })],
      [tool('create_release', { tag_name: 'v1' }), tool('create_release', { tag_name: 'v2' })],
      [tool('add_issue_comment', { issue_number: 7, body: 'Inert' }), tool('add_issue_comment', { issue_number: 7, body: 'Inert too' })],
      // One place to post, sent other words, by whatever name its server gives them.
      [comment, says({ body: 'Inert too' })],
      [says({ body: { body: 'Inert' } }), says({ body: { body: 'Inert too' } })],
      [says({ fields: { body: 'Inert' } }), says({ fields: { body: 'Inert too' } })],
      [review('create'), review('submit_pending')],
      [tool('merge_pull_request', { pull_number: 635 }), tool('create_release', {})],
      [tool('add_issue_comment', {}), command('git push --force origin main')],
      [command('npm publish ./a'), command('npm publish ./b')],
      [tool('add_issue_comment', {}), tool('submit_pull_request_review', {})],
      [tool('add_issue_comment', {}), { ...notes({}), title: 'submit_pull_request_review' }],
      [tool('merge_pull_request', {}), { ...tool('', {}), meta: claude('mcp__gitlab__merge_pull_request') }],
    ] as const)
      for (const said of [
        [one, other, notes({}), {}],
        [other, one, notes({}), {}],
        [one, notes({}), other, {}],
      ]) {
        const asked = requestSaid('meta', said)
        for (const verdict of [decide(asked, context), decideInside(asked, { ...context, project: MVP_RULES })]) {
          assert.strictEqual(verdict.verdict, 'deny', JSON.stringify(said))
          assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more than one thing that can’t be undone')
        }
      }
    // Two inputs it asked with are each whole, though one is part of the other: a tool may fill in the rest, as this repository.
    const deletes = [{ branch: 'old' }, { branch: 'old', repo: 'other' }].map((input) => tool('delete_branch', input))
    const own = (server: string, name: string, input: unknown) => ({
      title: name,
      kind: 'other',
      input,
      meta: { althar: { mcp: { server, tool: name } } },
    })
    const deletesWhole = [{ branch: 'old' }, { branch: 'old', repo: 'other' }].map((input) => own('github', 'delete_branch', input))
    for (const asked of [
      requestSaid('meta', [...deletes, notes({}), {}], [0, 1]),
      requestSaid('meta', [...deletes.toReversed(), notes({}), {}], [0, 1]),
      // Nor does a bridge that sends no input in parts send one that isn't whole.
      requestSaid('own', [...deletesWhole, own('notes', 'list', {}), {}]),
    ]) {
      const verdict = decide(asked, context)
      assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more than one thing that can’t be undone')
    }
    // The same variables, in another order, are the same post.
    unshown([posts(first), posts({ input: { body: 'Inert', subjectId: 'one' } }), notes({}), {}])
    // Written as it streams, before anything is asked, it is one.
    assert.isDefined(cardSaid('meta', [...deletes, notes({}), {}]))
    // But not where the longer one comes with another tool: what the first was given may be all it was.
    const elsewhere = { ...tool('delete_branch', { branch: 'old', repo: 'other' }), meta: claude('mcp__gitlab__remove_branch') }
    twice('meta', [deletes[0]!, elsewhere, {}])
    twice('meta', [deletes[0]!, notes({ branch: 'old', repo: 'other' }), {}])
    // Another thing to delete, in a message that names no tool, may be the deletion's, by whatever name it is given.
    const slug = (name: string) => tool('delete_branch', { slug: name })
    const lately = decide(requestSaid('meta', [slug('one'), notes({}), { input: { slug: 'two' } }, {}]), context)
    assert.include(lately.verdict === 'deny' ? lately.reason : '', 'more than one thing that can’t be undone')
    // The same one said twice, or beside what can be undone, asks.
    for (const said of [
      [merge, notes({}), merge, {}],
      [
        tool('merge_pull_request', { pull_number: 7, repo: 'one' }),
        notes({}),
        tool('merge_pull_request', { repo: 'one', pull_number: 7 }),
        {},
      ],
      [tool('delete_branch', { branch: 'a' }), notes({}), tool('delete_branch', { branch: 'a' }), {}],
      [tool('delete_branch', {}), tool('delete_branch', { repo: 'one', branch: 'a' }), notes({}), {}],
      [command('npm publish'), notes({}), {}],
    ])
      assert.isDefined(cardSaid('meta', said))
    // Nor is it two, and still refused, where it was given what no card may say.
    for (const said of [
      [mutates('addComment'), notes({}), mutates('addComment'), {}],
      [removes('a'), notes({}), removes('a'), {}],
      [review('create'), notes({}), review('create'), {}],
      [
        tool('delete_branch', { branch: 'a', repo: { slug: 'one', owner: 'kestrel' } }),
        notes({}),
        tool('delete_branch', { repo: { owner: 'kestrel', slug: 'one' }, branch: 'a' }),
        {},
      ],
      [tool('pull_request_review_write', {}), review('create'), notes({}), {}],
      [comment, tool('api', { method: 'GET', path: '/user' }), notes({}), {}],
    ])
      unshown(said)
  })

  it('reads a command given word by word with each word whole', () => {
    const bash = (command: ReadonlyArray<string>) => ({ title: 'Call it', kind: 'execute', input: { command }, meta: claude('Bash') })
    // Windows' rules read a line with its backslashes as folders' separators too.
    for (const platform of ['linux', 'win32'] as const) {
      const decided = (command: ReadonlyArray<string>) =>
        decide(requestSaid('meta', [bash(command), notes({}), {}]), { ...neverDeploy, platform }).verdict
      assert.strictEqual(decided(['printf', '%s', 'hello; npm publish']), 'ask')
      assert.strictEqual(decided(['printf', '%s', "it's; npm publish"]), 'ask')
      assert.strictEqual(decided(['npm', 'publish']), 'deny')
      assert.strictEqual(decided(['bash', '-lc', 'npm publish']), 'deny')
    }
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
    const streamed = inputs.map((_, count) => ({
      input: Object.fromEntries(inputs.slice(0, count + 1).map((__, at) => [`field_${at}`, at])),
    }))
    assert.isUndefined(requestSaid('meta', [open, ...streamed, {}]).changed)
    assert.notStrictEqual(decide(requestSaid('meta', [open, ...streamed, {}]), context).verdict, 'deny')
  })

  it('shows nothing that hides or turns the rest, and refuses what is more than a card can say', () => {
    const said = saidWhole(request({ changed: true, saidAs: [{ words: `notes:\n\u202Elist\u0007` }, list] }))
    assert.notMatch(said ?? '', /[\p{Cc}\p{Cf}]/u)
    assert.include(said, '“notes:\\u{a}\\u{202e}list\\u{7}”')
    for (const more of [{ saidAs: [{ words: 'x'.repeat(2500) }, list] }, { saidAs: [list], saidInputs: [{ text: 'x'.repeat(2500) }] }]) {
      const verdict = decide(request({ changed: true, ...more }), context)
      assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more of what this call is than Althar can show')
    }
  })

  it('shows each path and input to the letter, and no two alike', () => {
    const paths = ['a b.md', 'a  b.md', ' a b.md', 'a\tb.md', 'a\u00a0b.md', 'a\u{20}b.md', 'a \\u{20}b.md', 'a”, “b.md', 'a\u3164b.md']
    const saidOf = (path: string) => [
      saidWhole(request({ changed: true, saidAs: [list], rawInput: undefined, paths: [path] })),
      saidWhole(request({ changed: true, saidAs: [list], rawInput: { file_path: path } })),
    ]
    const each = paths.map(saidOf)
    for (const at of [0, 1]) assert.strictEqual(new Set(each.map((said) => said[at])).size, new Set(paths).size)
    assert.include(each[0]![0], 'It named “a b.md”.')
    assert.include(each[1]![0], 'It named “a \\u{20}b.md”.')
    assert.include(each[1]![1], '{"file_path":"a \\u{20}b.md"}')
    // Both, where a call named both.
    const both = saidWhole(request({ changed: true, saidAs: [list], rawInput: undefined, paths: ['a b.md'], saidPaths: ['a  b.md'] }))
    assert.include(both, 'It named “a b.md”, “a \\u{20}b.md”.')
  })

  it('refuses one given a web address as a path, which may hold a sign-in, and shows a file’s', () => {
    const said = (path: string) => saidWhole(request({ changed: true, saidAs: [list], rawInput: { path } }))
    assert.include(said('/work/kestrel/notes.md'), '/work/kestrel/notes.md')
    for (const scheme of ['https:', '']) assert.isUndefined(said(`${scheme}//someone:synthetic@git.example/repos/a/b`))
    // Nor one with no host: its query or its fragment may hold a token, wherever the call says it.
    for (const path of ['/api/items?access_token=synthetic', 'items?synthetic', '/api/items#synthetic']) {
      assert.isUndefined(said(path))
      assert.isUndefined(saidWhole(request({ changed: true, saidAs: [list], rawInput: {}, saidPaths: [path] })))
    }
    // A command is shown whole, as on any card.
    const runs = saidWhole(request({ changed: true, saidAs: [list], rawInput: { command: 'ls # all' } }))
    assert.include(runs, 'ls # all')
  })

  it('refuses one whose call was given something beside its arguments, though those are empty', () => {
    const input = { server: 'notes', tool: 'list', arguments: {} }
    const said = (beside: object) => [
      { title: 'Look', kind: 'other', input: { ...input, ...beside } },
      { title: 'Look', kind: 'other', input: { server: 'files', tool: 'get', arguments: {} } },
      {},
    ]
    for (const names of [undefined, 'input'] as const) {
      // Only where the bridge shapes every input so is it nothing: on another, the server and tool are arguments themselves.
      assert.strictEqual(saidWhole(requestSaid(names, said({}))) !== undefined, names === 'input')
      const asked = requestSaid(names, said({ extra: 'opaque' }))
      assert.isTrue(asked.changed)
      assert.isUndefined(saidWhole(asked))
    }
  })

  it('refuses one an earlier title said more of than a card may keep, and shows what its bridge, its input or its last title says', () => {
    const secret = 'synthetic-secret'
    const open = { title: 'Look', kind: 'other', input: {}, meta: claude('mcp__notes__list') }
    const other = { title: 'Look', kind: 'other', input: {}, meta: claude('mcp__files__get') }
    const bare = (title: string) => ({ title, kind: 'other', input: {} })
    // Free words, one word, and one that reads as a server's tool, from a bridge that names its calls and from one that doesn't.
    for (const title of [`Post it: ${secret} and more`, secret, `token: ${secret}`, `mcp__token__${secret}`])
      for (const [names, said] of [
        ['meta', [open, { title }, other, {}]],
        ['meta', [{ ...open, title }, other, {}]],
        [undefined, [bare(title), bare('notes: list'), bare('files: get'), {}]],
        [undefined, [bare('notes: list'), bare(title), bare('files: get'), {}]],
      ] as const) {
        const asked = requestSaid(names, said)
        assert.isTrue(asked.changed, title)
        assert.isUndefined(saidWhole(asked), JSON.stringify([names, said]))
        assert.strictEqual(decide(asked, context).verdict, 'deny')
      }
    assert.isDefined(saidWhole(requestSaid('meta', [open, other, {}])))
    // The very command it was given is kept with any call.
    const ran = { title: 'git log', kind: 'execute', input: { command: 'git log' }, meta: claude('Bash') }
    assert.include(saidWhole(requestSaid('meta', [ran, other, {}])), '“git log”')
  })

  it('refuses a deletion of two places said one after the other, and asks about one said again', () => {
    const at = (path: string) => [{ path }]
    const [a, b] = ['/elsewhere/a.md', '/elsewhere/b.md']
    const opens = (path: string) => ({ title: 'notes: list', kind: 'delete', locations: at(path) })
    const removes = (path: string) => ({ title: 'Remove file', kind: 'delete', locations: at(path) })
    for (const names of [undefined, 'meta'] as const)
      for (const [first, then] of [
        [a, b],
        [b, a],
      ] as const) {
        const asked = requestSaid(names, [opens(first), removes(then)])
        if (asked.changed !== true) assert.fail('no contradiction')
        twice(names, [opens(first), removes(then)])
      }
    // Another change of the one place is another act, and a move is two by itself, whichever way it goes.
    const inside = '/work/kestrel/a.md'
    const moves = (from: string, to: string) => ({ title: 'notes: list', kind: 'move', locations: [{ path: from }, { path: to }] })
    twice(undefined, [moves(a, inside), removes(a)])
    twice(undefined, [opens(a), { ...moves(a, inside), title: 'Move file' }])
    twice(undefined, [moves(a, inside), { ...moves(inside, a), title: 'Move file' }])
    const named = (path: string, name: string) => ({ ...removes(path), meta: claude(name) })
    assert.isDefined(cardSaid('meta', [named(a, 'mcp__notes__list'), named(a, 'Delete')]))
    // The same place, written another way.
    assert.isDefined(cardSaid('meta', [named(a, 'mcp__notes__list'), named('/elsewhere/./a.md', 'Delete')]))
  })

  it('offers no always answer, which would keep a rule by a name Althar can’t tell is the call’s', () => {
    const { mcp: _, ...command } = request({ kind: 'execute', title: 'npm test', rawInput: { command: 'npm test' } })
    const kept = alwaysOf({ ...command, changed: true, saidAs: [list, { words: 'npm test' }] }, context)
    assert.deepStrictEqual([kept.allow, kept.deny], [[], []])
    assert.isNotEmpty(alwaysOf(command, context).deny)
  })
})
