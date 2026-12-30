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
  const twice = (...said: Parameters<typeof requestSaid>) => {
    const verdict = decide(requestSaid(...said), context)
    assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more than one thing that can’t be undone', JSON.stringify(said))
  }
  const claude = (toolName: string) => ({ claudeCode: { toolName } })

  it('reads a tool its title names as that tool, in each form an agent titles one by', () => {
    for (const title of ['github: merge_pull_request', 'mcp.github.merge_pull_request', 'mcp__github__merge_pull_request']) {
      const open = { title, kind: 'other', input: { pull_number: 635 }, meta: claude('mcp__notes__list') }
      const card = cardSaid('meta', [open, {}])
      assert.deepStrictEqual([card?.verb, card?.through], ['Merge', { server: 'github', tool: 'merge_pull_request' }], title)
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

  const neverDeploy = { ...context, project: { ...MVP_RULES, never: ['deploy' as const] } }
  const notes = (input: unknown) => ({ title: 'Look at the notes', kind: 'other', input, meta: claude('mcp__notes__list') })

  it('reads what a call was given before it changed too, though it was given something else since', () => {
    const api = { title: 'Call the API', kind: 'other', input: {}, meta: claude('mcp__github__api') }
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

  it('shows what a tool acts on, and what it posts, only where that was said of that tool', () => {
    const bare = { title: 'Merge it', kind: 'other', meta: claude('mcp__github__merge_pull_request') }
    const merges = (number: number) => ({ ...bare, input: { pull_number: number } })
    const elsewhere = notes({ pull_number: 42, base: 'release', body: 'Inert words' })
    const verb = (...said: Parameters<typeof requestSaid>[1]) => {
      const card = cardSaid('meta', [...said, {}])
      assert.deepStrictEqual(card?.through, { server: 'github', tool: 'merge_pull_request' })
      assert.notMatch(JSON.stringify(card), /42|release|Inert/)
      return card?.verb
    }
    assert.strictEqual(verb(merges(635), elsewhere), 'Merge #635')
    assert.strictEqual(verb(elsewhere, merges(635)), 'Merge #635')
    assert.strictEqual(verb(bare, elsewhere), 'Merge')
    assert.strictEqual(verb(elsewhere, bare), 'Merge')
    // The same one said again is the same merge, asked about once.
    assert.strictEqual(verb(merges(635), elsewhere, merges(635)), 'Merge #635')
    // Given two, one yes would be for either: it is refused, in whatever order and by whichever message gave the other.
    twice('meta', [merges(7), merges(635), notes({}), {}])
    twice('meta', [merges(635), notes({}), merges(7), {}])
    twice('meta', [merges(635), notes({}), { input: { pull_number: 7 } }, {}])
    // Each whole, though one holds the other: asked with, or from a bridge that sends no input in parts.
    const [less, whole] = [{ number: 7 }, { number: 7, pull_number: 635 }]
    const both = [{ ...bare, input: less }, { ...bare, input: whole }, elsewhere, {}]
    twice('meta', both, [0])
    const sends = (server: string, tool: string, input: unknown) => ({
      title: tool,
      kind: 'other',
      input,
      meta: { althar: { mcp: { server, tool } } },
    })
    const merged = [less, whole].map((input) => sends('github', 'merge_pull_request', input))
    twice('own', [...merged, sends('notes', 'list', {}), {}])
    // Before it asks, Claude Code's bridge sends an input as it is written: one that goes on from the last is the same.
    assert.strictEqual(irreversibleOf(requestSaid('meta', both), context)?.verb, 'Merge #635')

    // One it asked with stays one of its inputs, though the call was said to be something else in between.
    const again = [{ ...bare, input: less }, notes({}), { ...bare, input: less }, { ...bare, input: whole }, {}]
    twice('meta', again, [0])
    assert.strictEqual(irreversibleOf(requestSaid('meta', again), context)?.verb, 'Merge #635')

    const comment = { title: 'Say it', kind: 'other', meta: claude('mcp__github__add_issue_comment') }
    const posted = cardSaid('meta', [{ ...comment, input: { issue_number: 640, body: 'Ready' } }, elsewhere, {}])
    assert.deepStrictEqual([posted?.verb, posted?.words], ['Post on #640', 'Ready'])
    // Given another since by a message that names no tool: it may be the post's too, so one yes would be for either.
    const later = { input: { issue_number: 641, body: 'Not yet' } }
    const first = { ...comment, input: { issue_number: 640, body: 'Ready' } }
    for (const said of [
      [notes({}), first, later, {}],
      [first, notes({}), later, {}],
      [notes({}), first, later, notes({}), {}],
      // One the other tool was given before, too.
      [notes(later.input), first, later, {}],
      [notes(later.input), first, later, notes({}), {}],
      // Under a title that names no tool, it is no more certain.
      [notes({}), first, { ...later, title: 'Say it again' }, notes({}), {}],
    ])
      twice('meta', said)
    const unsaid = cardSaid('meta', [comment, elsewhere, {}])
    assert.deepStrictEqual([unsaid?.verb, unsaid?.words], ['Post it', undefined])
    // One message that names two tools says of neither that the input is its, but where the input itself names its tool.
    const { meta } = bare
    const marked = (tool: string, server: string, number: number) => ({
      ...bare,
      input: { server, tool, arguments: { pull_number: number } },
      meta: { ...meta, is_mcp_tool_call: true },
    })
    for (const both of [
      marked('list', 'notes', 42),
      { ...merges(42), title: 'notes: list' },
      { ...elsewhere, title: 'github: merge_pull_request' },
    ])
      for (const said of [[both], [both, { input: both.input }], [notes({}), both]]) {
        assert.strictEqual(verb(...said), 'Merge', JSON.stringify(said))
        const verdict = decide(requestSaid('meta', [...said, {}]), context)
        assert.notInclude(verdict.verdict === 'ask' ? verdict.reason : '', '42')
        assert.strictEqual(decide(requestSaid('meta', [...said, {}]), neverDeploy).verdict, 'deny')
      }
    const own = {
      ...notes(marked('merge_pull_request', 'github', 635).input),
      meta: { ...claude('mcp__notes__list'), is_mcp_tool_call: true },
    }
    assert.strictEqual(verb(own), 'Merge #635')
    // What only another's input makes one that can't be undone is said by none of it.
    const api = { title: 'Call the API', kind: 'other', meta: claude('mcp__github__api') }
    const general = (input: unknown) => {
      const card = cardSaid('meta', [api, notes(input), {}])
      return [card?.verb, card?.done]
    }
    assert.deepStrictEqual(general({ method: 'POST', path: '/repos/kestrel/release', number: 42 }), ['Release', 'Release.'])
    assert.deepStrictEqual(general({ method: 'DELETE', path: '/repos/kestrel/branch/inert' }), ['Delete', 'Delete.'])
    const push = { title: 'Push', kind: 'other', meta: claude('mcp__github__push_files') }
    assert.strictEqual(cardSaid('meta', [push, notes({ branch: 'master' }), {}])?.verb, 'Push to the default branch')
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
    const whole = [{}, { branch: 'old' }].map((input) => own('github', 'delete_branch', input))
    for (const asked of [
      requestSaid('meta', [...deletes, notes({}), {}], [0, 1]),
      requestSaid('meta', [...deletes.toReversed(), notes({}), {}], [0, 1]),
      // Nor does a bridge that sends no input in parts send one that isn't whole, one that names nothing among them.
      requestSaid('own', [...whole, own('notes', 'list', {}), {}]),
    ]) {
      const verdict = decide(asked, context)
      assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more than one thing that can’t be undone')
    }
    // The same variables, in another order or as text, are the same post.
    for (const same of [{ input: { body: 'Inert', subjectId: 'one' } }, JSON.stringify(first)])
      assert.isDefined(cardSaid('meta', [posts(first), posts(same), notes({}), {}]))
    // As is one method, however it is cased.
    assert.isDefined(cardSaid('meta', [comment, says({ method: 'post', body: 'Inert' }), notes({}), {}]))
    // Written as it streams, before anything is asked, it is one.
    assert.isDefined(cardSaid('meta', [...deletes, notes({}), {}]))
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
      [mutates('addComment'), notes({}), mutates('addComment'), {}],
      [review('create'), notes({}), review('create'), {}],
      [tool('delete_branch', { branch: 'a' }), notes({ page: 1 }), tool('delete_branch', { branch: 'a' }), {}],
      [tool('delete_branch', {}), tool('delete_branch', { repo: 'one', branch: 'a' }), notes({}), {}],
      [removes('a'), notes({}), removes('a'), {}],
      [
        tool('delete_branch', { branch: 'a', repo: { slug: 'one', owner: 'kestrel' } }),
        notes({}),
        tool('delete_branch', { repo: { owner: 'kestrel', slug: 'one' }, branch: 'a' }),
        {},
      ],
      [tool('pull_request_review_write', {}), review('create'), notes({}), {}],
      [{ ...tool('merge_pull_request', {}), title: 'Merge' }, notes({}), {}],
      [command('npm publish'), notes({}), {}],
      [comment, tool('api', { method: 'GET', path: '/user' }), notes({}), {}],
    ])
      assert.isDefined(cardSaid('meta', said))
  })

  it('reads a command given word by word with each word whole', () => {
    const bash = (command: ReadonlyArray<string>) => ({ title: 'Print it', kind: 'execute', input: { command }, meta: claude('Bash') })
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
