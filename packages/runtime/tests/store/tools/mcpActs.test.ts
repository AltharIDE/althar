import { mcpCallOf, type PermissionRequest } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'

import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { mcpActOf } from '../../../src/store/tools/mcpActs'
import { MVP_RULES, type RuleContext } from '../../../src/policy/rules/ruleContext'
import { decide } from '../../../src/policy/rules/rules'

const context: RuleContext = { worktree: '/work/althar/runs', defaultBranch: 'main', taskBranch: 'althar/runs' }
const everything: RuleContext = { ...context, project: { ...MVP_RULES, mode: 'allow' } }

// A call as Claude Code's bridge names one: the tool's own name in its `_meta`, which is all that names it.
const named = (toolName: string, title = toolName) => mcpCallOf({ title, kind: 'other', meta: { claudeCode: { toolName } } }, 'meta')

const call = (title: string, rawInput: unknown, meta?: unknown): PermissionRequest => {
  const mcp = meta === undefined ? named(title) : mcpCallOf({ title, kind: 'other', meta }, 'meta')
  return {
    sessionId: 's',
    toolCallId: 't',
    title,
    kind: 'other',
    rawInput,
    paths: [],
    options: [],
    ...(mcp === undefined ? {} : { mcp }),
  }
}

describe('MCP calls', () => {
  it('names the server and tool as the agent’s bridge says them, and never Althar’s own', () => {
    assert.deepStrictEqual(named('mcp__github__merge_pull_request'), { server: 'github', tool: 'merge_pull_request' })
    assert.deepStrictEqual(named('mcp__gh__merge_pull_request', 'Merge pull request'), { server: 'gh', tool: 'merge_pull_request' })
    assert.isUndefined(named('mcp__althar__push_task'))
    assert.isUndefined(named('Bash', 'git push origin HEAD'))
    // Where the bridge names none, a call to one of the person's servers is still read by its title, so the rules hold it.
    for (const title of ['mcp__github__merge_pull_request', 'mcp.github.merge_pull_request'])
      assert.deepStrictEqual(mcpCallOf({ title, kind: 'other' }, undefined), { server: 'github', tool: 'merge_pull_request' }, title)
  })

  it('reads a read as a read, and an act by what it does', () => {
    assert.isFalse(mcpActOf({ server: 'github', tool: 'get_pull_request' }, { pull_number: 612 }).acts)
    assert.isFalse(mcpActOf({ server: 'playwright', tool: 'browser_take_screenshot' }, {}).acts)
    const moved = mcpActOf({ server: 'linear', tool: 'update_issue' }, { id: 'DEV-188', stateId: 'review' })
    assert.isTrue(moved.acts)
    assert.isUndefined(moved.kind)
    assert.strictEqual(moved.done, 'Update issue DEV-188')
  })

  it('reads a merge, a release, a post and a deletion as what can’t be undone', () => {
    const merge = mcpActOf({ server: 'github', tool: 'merge_pull_request' }, { pull_number: 635, base: 'main' })
    assert.strictEqual(merge.kind, 'publish')
    assert.strictEqual(merge.verb, 'Merge #635')
    assert.include(merge.stays ?? '', 'main’s history')
    assert.strictEqual(mcpActOf({ server: 'github', tool: 'create_release' }, {}).kind, 'publish')
    const post = mcpActOf({ server: 'github', tool: 'add_issue_comment' }, { issue_number: 640, body: 'This one may not be needed.' })
    assert.strictEqual(post.kind, 'speak')
    assert.strictEqual(post.verb, 'Post on #640')
    assert.strictEqual(post.words, 'This one may not be needed.')
    assert.strictEqual(mcpActOf({ server: 'slack', tool: 'send_message' }, { text: 'Shipped' }).kind, 'speak')
    assert.strictEqual(mcpActOf({ server: 'github', tool: 'delete_branch' }, { branch: 'feature' }).kind, 'history')
    assert.strictEqual(mcpActOf({ server: 'github', tool: 'push_files' }, { branch: 'main' }).kind, 'history')
    // A review still pending, or a draft, isn't anyone's to read yet; submitting it is.
    assert.isUndefined(mcpActOf({ server: 'github', tool: 'create_pending_pull_request_review' }, {}).kind)
    assert.strictEqual(mcpActOf({ server: 'github', tool: 'submit_pending_pull_request_review' }, { pullNumber: 612 }).kind, 'speak')
  })

  it('reads a general call by its mutation or its method', () => {
    assert.isFalse(mcpActOf({ server: 'github', tool: 'graphql' }, { query: '{ viewer { login } }' }).acts)
    assert.strictEqual(
      mcpActOf({ server: 'github', tool: 'graphql' }, { query: 'mutation { mergePullRequest(input: {}) { clientMutationId } }' }).kind,
      'publish',
    )
    assert.isFalse(mcpActOf({ server: 'gitlab', tool: 'api' }, { method: 'GET', path: '/projects/1/merge_requests' }).acts)
    assert.strictEqual(
      mcpActOf({ server: 'gitlab', tool: 'api' }, { method: 'PUT', path: '/projects/1/merge_requests/2/merge' }).kind,
      'publish',
    )
  })

  it('reads a call a gateway passes on by that one’s own name, but not where the gateway’s tool only reads', () => {
    const merges = { server: 'github', tool: 'merge_pull_request', arguments: { pull_number: 635 } }
    const act = mcpActOf({ server: 'gateway', tool: 'call' }, merges)
    assert.deepStrictEqual([act.server, act.tool, act.kind, act.verb], ['gateway', 'call', 'publish', 'Merge #635'])
    // Through two of them, and in the call Codex's bridge gives as its input.
    assert.strictEqual(mcpActOf({ server: 'a', tool: 'call' }, { server: 'b', tool: 'call', arguments: merges }).kind, 'publish')
    assert.isUndefined(mcpActOf({ server: 'gateway', tool: 'describe_tool' }, merges).kind)
    assert.isUndefined(mcpActOf({ server: 'gateway', tool: 'call' }, { ...merges, tool: 'get_pull_request' }).kind)
    // Nor past a tool that only reads, further in: what it is given is what it describes. On Codex's bridge too.
    const describes = { server: 'docs', tool: 'describe_tool', arguments: merges }
    const codexs = { server: 'gateway', tool: 'call', arguments: describes }
    for (const input of [describes, codexs]) assert.isUndefined(mcpActOf({ server: 'gateway', tool: 'call' }, input).kind)
  })

  it('says on the card where a gateway passes a call on to, so two of them read apart', () => {
    const staysOf = (server: string, repo: string, bridge: 'claude' | 'codex' = 'claude') => {
      const given = { server, tool: 'merge_pull_request', arguments: { owner: 'kestrel', repo, pull_number: 7 } }
      const rawInput = bridge === 'claude' ? given : { server: 'gateway', tool: 'call', arguments: given }
      const card = irreversibleOf({ ...call('Call it', rawInput), mcp: { server: 'gateway', tool: 'call' } }, everything)
      assert.strictEqual(card?.verb, 'Merge #7')
      assert.deepStrictEqual(card?.through, { server: 'gateway', tool: 'call' })
      return card?.stays ?? ''
    }
    assert.include(staysOf('github', 'kestrel'), 'It’s passed on to github: merge_pull_request, kestrel/kestrel. Its commits stay')
    assert.strictEqual(staysOf('github', 'kestrel', 'codex'), staysOf('github', 'kestrel'))
    assert.strictEqual(new Set([staysOf('github', 'kestrel'), staysOf('forge', 'kestrel'), staysOf('github', 'heron')]).size, 3)
    // Of an address, only the repository and the change in it, never what may be a secret; and no free words.
    const api = (path: string, more: object = {}) =>
      mcpActOf({ server: 'gateway', tool: 'call' }, { server: 'one', tool: 'api', arguments: { method: 'POST', path, ...more } }).goes
    assert.strictEqual(
      api('/repos/kestrel/kestrel/pulls/7/merge?token=synthetic'),
      'It’s passed on to one: api, repos/kestrel/kestrel/pulls/7.',
    )
    assert.strictEqual(api('/hooks/synthetic-secret/merge', { branch: 'two words' }), 'It’s passed on to one: api.')
    assert.isUndefined(mcpActOf({ server: 'github', tool: 'merge_pull_request' }, { pull_number: 7 }).goes)
  })

  it('says on the card which host a merge goes to, and nothing else of its address', () => {
    const staysOf = (url: string, passed = true) => {
      const given = { method: 'POST', url }
      const rawInput = passed ? { server: 'web', tool: 'api', arguments: given } : given
      return irreversibleOf({ ...call('Call it', rawInput), mcp: { server: 'gateway', tool: 'api' } }, everything)?.stays ?? ''
    }
    const at = (host: string) =>
      `https://someone:synthetic-secret@${host}/api/v3/repos/kestrel/kestrel/pulls/7/merge?token=synthetic#synthetic`
    const place = 'repos/kestrel/kestrel/pulls/7. Its commits stay'
    assert.include(staysOf(at('git.one.example')), `It’s passed on to web: api, git.one.example, ${place}`)
    assert.include(staysOf(at('git.two.example:8443')), `It’s passed on to web: api, git.two.example:8443, ${place}`)
    // Asked for with no gateway between, too.
    assert.include(staysOf(at('git.two.example:8443'), false), `It goes to git.two.example:8443, ${place}`)
    for (const passed of [true, false]) assert.notInclude(staysOf(at('git.one.example'), passed), 'synthetic')
  })

  it('says nothing of an address but its host and path, on the whole card, in its reason and in what is kept of the call', () => {
    const at = (host: string) =>
      `https://synthetic-user:synthetic-pass@${host}/api/v4/projects/1/repository/branches/old?token=synthetic-query#synthetic-fragment`
    // One no parser takes, for its port, among them.
    for (const url of [at('git.one.example'), at('git.one.example:port'), at('git.one.example').slice('https:'.length)])
      for (const key of ['url', 'path', 'endpoint'])
        for (const method of ['DELETE', 'POST'])
          for (const passed of [true, false]) {
            const given = { method, [key]: url }
            const rawInput = passed ? { server: 'web', tool: 'api', arguments: given } : given
            const request = { ...call('Call it', rawInput), mcp: { server: 'gateway', tool: 'api' } }
            const [card, verdict, act] = [irreversibleOf(request, everything), decide(request, everything), mcpActOf(request.mcp, rawInput)]
            assert.strictEqual(verdict.verdict, method === 'DELETE' ? 'ask' : 'allow')
            if (method === 'DELETE') assert.include(card?.verb, 'projects 1 repository branches old')
            assert.notInclude(JSON.stringify([card, verdict, act]), 'synthetic')
          }
    // What only its query says it does is judged all the same, and named by no more than that.
    const asked = (path: string) => {
      const request = { ...call('Call it', { method: 'POST', path }), mcp: { server: 'web', tool: 'api' } }
      const { verb, rules } = mcpActOf(request.mcp, request.rawInput)
      const never = { ...everything, project: { ...MVP_RULES, mode: 'allow' as const, never: rules ?? [] } }
      assert.notInclude(JSON.stringify([irreversibleOf(request, everything), decide(request, never)]), 'synthetic')
      return [verb, rules, decide(request, everything).verdict, decide(request, never).verdict]
    }
    assert.deepStrictEqual(asked('/changes/7?action=merge&token=synthetic'), ['Merge', ['deploy'], 'ask', 'deny'])
    assert.deepStrictEqual(asked('/operations?action=deploy&token=synthetic'), ['Deploy', ['deploy'], 'ask', 'deny'])
    assert.deepStrictEqual(asked('/operations?draft=synthetic&action=release'), ['Release', ['deploy'], 'ask', 'deny'])
    assert.deepStrictEqual(asked('/operations?action=comment&token=synthetic'), ['Post it', ['speak'], 'ask', 'deny'])
    assert.deepStrictEqual(asked('/operations?action=delete&what=branch&token=synthetic'), [
      'Delete branch act operations',
      ['delete-branch'],
      'ask',
      'deny',
    ])
  })

  it('keeps a call by the rules of its gateway’s own act and of what it passes on alike, however its bridge gives it', () => {
    const given = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/7/merge', server: 'git', tool: 'force_push_branch' }
    const pair = { server: 'gateway', tool: 'api' }
    for (const rawInput of [given, { ...pair, arguments: given }]) {
      const act = mcpActOf(pair, rawInput)
      assert.deepStrictEqual([act.verb, act.rules], ['Merge and force push branch', ['deploy', 'force-push']])
      assert.include(act.goes, 'It’s passed on to git: force_push_branch')
      for (const never of ['force-push', 'deploy'] as const) {
        const rules = { ...everything, project: { ...MVP_RULES, mode: 'allow' as const, never: [never] } }
        assert.strictEqual(decide({ ...call('Call it', rawInput), mcp: pair }, rules).verdict, 'deny')
      }
    }
  })

  it('says on the card each thing a yes covers, where a gateway’s own act and what it passes on are two', () => {
    const pair = { server: 'gateway', tool: 'post_comment' }
    const merges = { method: 'POST', path: '/repos/kestrel/kestrel/pulls/7/merge', number: 7 }
    const given = { server: 'web', tool: 'api', arguments: merges }
    for (const rawInput of [given, { ...pair, arguments: given }]) {
      const request = { ...call('Call it', rawInput), mcp: pair }
      assert.strictEqual(decide(request, everything).verdict, 'ask')
      const card = irreversibleOf(request, everything)
      assert.deepStrictEqual([card?.verb, card?.done], ['Post on #7 and merge #7', 'Posted on #7 and merged #7.'])
      assert.include(card?.stays, 'Everyone watching it is told at once')
      assert.include(card?.stays, 'Its commits stay in the base branch’s history')
    }
    // Two of one rule are two things still, and one thing read twice is one.
    const tags = mcpActOf({ server: 'gateway', tool: 'create_release' }, { server: 'web', tool: 'api', arguments: merges })
    assert.deepStrictEqual([tags.verb, tags.rules], ['Release #7 and merge #7', ['deploy']])
    assert.strictEqual(mcpActOf({ server: 'gateway', tool: 'api' }, given).verb, 'Merge #7')
  })

  it('keeps a call a gateway passes on by the rule it is kept by when asked for directly', () => {
    const verdictOf = (never: 'force-push' | 'delete-branch', tool: string, passed: boolean) => {
      const given = { branch: 'feature' }
      const request = passed
        ? { ...call('Call it', { server: 'github', tool, arguments: given }), mcp: { server: 'gateway', tool: 'call' } }
        : { ...call('Call it', given), mcp: { server: 'github', tool } }
      return decide(request, { ...everything, project: { ...MVP_RULES, mode: 'allow', never: [never] } }).verdict
    }
    for (const passed of [false, true]) {
      assert.strictEqual(verdictOf('force-push', 'force_push_branch', passed), 'deny')
      assert.strictEqual(verdictOf('delete-branch', 'force_push_branch', passed), 'ask')
      assert.strictEqual(verdictOf('delete-branch', 'delete_branch', passed), 'deny')
      assert.strictEqual(verdictOf('force-push', 'delete_branch', passed), 'ask')
    }
  })

  it('asks before a merge through the person’s server, with everything allowed, and lets the rest through', () => {
    const merge = decide(call('mcp__github__merge_pull_request', { pull_number: 635 }), everything)
    assert.strictEqual(merge.verdict, 'ask')
    assert.strictEqual(decide(call('mcp__github__get_pull_request', { pull_number: 635 }), everything).verdict, 'allow')
    assert.strictEqual(decide(call('mcp__linear__update_issue', { id: 'DEV-188' }), everything).verdict, 'allow')
    // Never for a kind holds for an MCP call of it too.
    const never: RuleContext = { ...context, project: { ...MVP_RULES, mode: 'allow', never: ['speak'] } }
    assert.strictEqual(decide(call('mcp__github__add_issue_comment', { issue_number: 1, body: 'hi' }), never).verdict, 'deny')
  })

  it('asks before a merge through the person’s server on an agent whose bridge names no tool, read by its title', () => {
    const titled = (title: string): PermissionRequest => {
      const mcp = mcpCallOf({ title, kind: 'other', input: { pull_number: 635 } }, undefined)
      return { ...call(title, { pull_number: 635 }, {}), ...(mcp === undefined ? {} : { mcp }) }
    }
    for (const title of ['mcp__github__merge_pull_request', 'mcp.github.merge_pull_request']) {
      assert.strictEqual(decide(titled(title), everything).verdict, 'ask', title)
      assert.strictEqual(irreversibleOf(titled(title), everything)?.verb, 'Merge #635', title)
    }
    assert.strictEqual(decide(titled('mcp__github__get_pull_request'), everything).verdict, 'allow')
  })

  it('reads a call Codex’s bridge asks for by the arguments inside it, as kind execute, marked an MCP tool’s', () => {
    // codex-acp 2.18.0 titles it `<server>: <tool>`, marks it, and gives the call itself as its input: `{ server, tool, arguments }`.
    const codex = (server: string, tool: string, args: Record<string, unknown>): PermissionRequest => {
      const rawInput = { server, tool, arguments: args }
      const mcp = mcpCallOf({ title: `${server}: ${tool}`, kind: 'execute', meta: { is_mcp_tool_call: true }, input: rawInput }, 'input')
      return { ...call(`${server}: ${tool}`, rawInput), kind: 'execute', ...(mcp === undefined ? {} : { mcp }) }
    }
    const merge = codex('gitlab', 'api', { method: 'PUT', path: '/projects/1/merge_requests/2/merge' })
    assert.deepStrictEqual(merge.mcp, { server: 'gitlab', tool: 'api' })
    assert.strictEqual(decide(merge, everything).verdict, 'ask')
    assert.strictEqual(decide(codex('gitlab', 'api', { method: 'GET', path: '/projects/1/merge_requests' }), everything).verdict, 'allow')
    const named = irreversibleOf(codex('github', 'merge_pull_request', { pull_number: 635, base: 'main' }), everything)
    assert.strictEqual(named?.verb, 'Merge #635')
    assert.include(named?.stays ?? '', 'main’s history')
  })

  it('asks before publishing, a release, a merge or tearing down with everything allowed, and lets a deploy through', () => {
    const run = (command: string) => decide({ ...call(command, { command }), kind: 'execute' }, everything).verdict
    assert.strictEqual(run('npm publish'), 'ask')
    assert.strictEqual(run('terraform destroy'), 'ask')
    assert.strictEqual(run('fly deploy'), 'allow')
    assert.strictEqual(irreversibleOf({ ...call('npm publish', { command: 'npm publish' }), kind: 'execute' }, everything)?.kind, 'publish')
  })

  it('says on the card what can’t be undone and where the call goes', () => {
    assert.deepStrictEqual(
      irreversibleOf(call('mcp__github__add_issue_comment', { issue_number: 640, body: 'Not needed once #635 merges.' }), everything),
      {
        kind: 'speak',
        verb: 'Post on #640',
        done: 'Posted on #640.',
        stays: 'Everyone watching it is told at once; it can’t be called back.',
        words: 'Not needed once #635 merges.',
        through: { server: 'github', tool: 'add_issue_comment' },
      },
    )
    const forced: PermissionRequest = {
      ...call('git push --force origin main', { command: 'git push --force origin main' }),
      kind: 'execute',
    }
    assert.strictEqual(irreversibleOf(forced, everything)?.kind, 'history')
    assert.deepStrictEqual(irreversibleOf(forced, everything)?.through, { command: 'git push --force origin main' })
    assert.isUndefined(irreversibleOf(call('mcp__github__get_pull_request', { pull_number: 1 }), everything))
  })

  it('says each kind of command that can’t be undone in its own words, and a merge through a server with no words to post', () => {
    const card = (command: string) => {
      const found = irreversibleOf({ ...call(command, { command }), kind: 'execute' }, everything)
      return found === undefined ? undefined : `${found.kind}: ${found.verb}`
    }
    assert.strictEqual(card('git push origin main'), 'history: Push to main')
    assert.strictEqual(card('git push origin --delete feature/other'), 'history: Delete it')
    const merge = irreversibleOf(call('mcp__github__merge_pull_request', { pull_number: 635 }), everything)
    assert.strictEqual(merge?.kind, 'publish')
    assert.isUndefined(merge?.words)
    assert.deepStrictEqual(merge?.through, { server: 'github', tool: 'merge_pull_request' })
  })
})

describe('root on a worker, as its card says it', () => {
  it('names what it runs as root and what that changes', () => {
    const asked = { ...call('sudo apt-get install -y git', { command: 'sudo apt-get install -y git' }), kind: 'execute' as const }
    assert.deepStrictEqual(irreversibleOf(asked, { ...everything, worker: 'runner-1' }), {
      kind: 'history',
      verb: 'Run it as root',
      done: 'Ran as root.',
      stays: 'It changes runner-1 itself, for every task and user on it.',
      through: { command: 'sudo apt-get install -y git' },
    })
    assert.strictEqual(irreversibleOf(asked, everything), undefined)
  })
})
