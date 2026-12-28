import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'

import { externalDefinition } from '../../src/registry/catalog'
import { agents, PLAIN_STRATEGY } from '../../src/registry/registry'
import { goReadable } from '../../src/usage/usageSources'

/*
 * Where agents differ, as each agent's entry says it (`strategy`, docs/plans/refactor.md, 3.3): what the runtime asked
 * by an agent's id before, each agent taking the branch its id took. A change here is a change to what one agent does.
 */

describe('each agent’s strategy', () => {
  it('says where it differs, each agent as the runtime told it by its id before', () => {
    const facts = Object.fromEntries(
      Object.values(agents).map(({ id, strategy }) => [
        id,
        {
          compacts: strategy.compacts,
          usage: strategy.usage,
          ...(strategy.usageWhileWorking === undefined ? {} : { usageWhileWorking: true }),
          ...(strategy.sharesWeek === undefined ? {} : { sharesWeek: strategy.sharesWeek }),
          ...(strategy.maker === undefined ? {} : { maker: strategy.maker }),
          ...(strategy.plan === undefined ? {} : { plan: strategy.plan }),
          ...(strategy.switchers === undefined ? {} : { switchers: true }),
          ...(strategy.sharesOthers === undefined ? {} : { sharesOthers: true }),
          ...(strategy.usualOnDevice === undefined ? {} : { usualOnDevice: strategy.usualOnDevice }),
          ...(strategy.signInHost === undefined ? {} : { signInHost: strategy.signInHost }),
          ...(strategy.sessionLog === undefined ? {} : { sessionLog: true }),
          ...(strategy.steers === undefined ? {} : { steers: true }),
        },
      ]),
    )
    const plain = { compacts: false, usage: 'plan' } as const
    assert.deepStrictEqual(facts, {
      // Compacts on Althar's word; steers a turn it is in; its sessions say their windows; Anthropic's alone; ccam's
      // folders; its usual account in the profile in a Flatpak.
      'claude-code': {
        compacts: true,
        steers: true,
        usage: 'sessions',
        maker: 'Anthropic',
        plan: 'Claude',
        switchers: true,
        usualOnDevice: 'claude-usual',
      },
      // Compacts; its app-server first; ChatGPT's week, which OpenCode shares; OpenAI's alone; codex-profiles' folders; its log.
      codex: {
        compacts: true,
        usage: 'channel',
        sharesWeek: 'openai',
        maker: 'OpenAI',
        plan: 'ChatGPT',
        switchers: true,
        sessionLog: true,
      },
      // Compacts; its listing of sign-ins by provider; its data folder is every program's.
      opencode: { compacts: true, usage: 'listing', plan: 'OpenCode', sharesOthers: true },
      // Its account read by Althar's own connection to GitHub.
      'copilot-direct': { ...plain, usage: 'connection' },
      // Its SDK's server first, for its premium requests, which starts a large server, so only while it works on a timer;
      // a GHE.com tenant, named as `copilot login --host` takes it.
      copilot: {
        ...plain,
        usage: 'channel',
        usageWhileWorking: true,
        signInHost: { variables: ['COPILOT_GH_HOST', 'GH_HOST'], flag: '--host' },
      },
      junie: plain,
      grok: plain,
      kimi: plain,
      // Its open sessions say what their account has used, as each turn ends.
      'mistral-vibe': { ...plain, usage: 'sessions' },
      'qwen-code': plain,
      antigravity: plain,
    })
  })

  it('has a channel of its own for each agent whose usage is read through one, and none for the rest', () => {
    for (const agent of Object.values(agents))
      assert.strictEqual(agent.usage !== undefined, agent.strategy.usage === 'channel', `${agent.id} has a usage channel`)
    assert.strictEqual(agents.codex.usage?.kind, 'codex-app-server')
    // Copilot's SDK's server, started as its SDK starts it, with what its sessions are started with.
    assert.strictEqual(agents.copilot.usage?.kind, 'copilot-sdk-server')
    assert.deepStrictEqual(agents.copilot.usage?.run('node'), {
      command: 'copilot',
      args: ['--headless', '--stdio', '--no-auto-update'],
      env: { COPILOT_AUTO_UPDATE: 'false', COPILOT_DISABLE_LOGIN_SHELL_ENV: '1' },
      inheritEnv: ['COPILOT_HOME', 'GH_HOST', 'COPILOT_GH_HOST'],
    })
  })

  it('finds accounts where the switchers people use keep them, each by its own folders', () => {
    const home = '/Users/dana'
    assert.deepStrictEqual(agents['claude-code'].strategy.switchers?.({}, home), [
      { tool: '~/.claude-*', within: home, prefix: '.claude-', not: ['.claude-code-router'] },
    ])
    assert.deepStrictEqual(agents.codex.strategy.switchers?.({}, home), [
      { tool: 'codex-profiles', within: home, prefix: '.codex-' },
      { tool: 'codex-profiles', within: join(home, 'Library', 'Application Support', 'Codex Profiles', 'accounts') },
      { tool: 'codex-account-switcher', within: join(home, '.local', 'share', 'codex-accounts', 'accounts') },
    ])
    // codex-account-switcher keeps its accounts where its own variable says.
    assert.strictEqual(
      agents.codex.strategy.switchers?.({ CODEX_ACCOUNTS_HOME: '/data/codex' }, home).at(-1)?.within,
      join('/data/codex', 'accounts'),
    )
    for (const agent of Object.values(agents).filter((one) => one.id !== 'claude-code' && one.id !== 'codex'))
      assert.isUndefined(agent.strategy.switchers, agent.id)
  })

  it('has none of its ways for an agent the person connects', () => {
    const connected = externalDefinition({
      id: 'acp-mine',
      name: 'Mine',
      command: 'mine',
      args: ['acp'],
      mode: 'default',
      readerMode: 'default',
      modeOption: 'mode',
      modelOption: 'model',
      effortOption: null,
      held: {},
      registryId: null,
      registryVersion: null,
    })
    assert.deepStrictEqual(connected.strategy, PLAIN_STRATEGY)
  })

  it('is what the runtime asks for every agent the lint knows by its id, and the lint knows them all', async () => {
    // The lint that refuses an agent's id decided by in the runtime (lint/agents.js) reads the registry's ids, and the
    // person's Claude Code's: an agent added here is one it refuses too.
    const lint = (await import(new URL('../../../../lint/agents.js', import.meta.url).href)) as { AGENT_IDS: ReadonlySet<string> }
    assert.deepStrictEqual([...lint.AGENT_IDS].sort(), [...Object.keys(agents), 'claude'].sort())
  })

  it('reads OpenCode Go through Go’s key or an OpenCode Console sign-in, and through nothing else', () => {
    assert.isTrue(goReadable([{ provider: 'opencode-go' }]))
    assert.isTrue(goReadable([{ provider: 'anthropic' }, { provider: 'opencode' }]))
    assert.isFalse(goReadable([{ provider: 'openai' }, { provider: 'github-copilot' }]))
    assert.isFalse(goReadable([]))
  })
})
