import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { agentServers, asCodexWrites, claudeLines, codexLines, openCodeLines, type ServerSpec } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { addServer, removeServer, serverDetail } from '../../../src/coordinator/tools/mcpAdd'
import { ownServers } from '../../../src/read/host/hostReads'
import { agentTools, repositoryServersOf, setToolRoles } from '../../../src/agents/tools/agentTools'
import { mask } from '../../../src/agents/tools/mcpLines'
import { keepOut, readRecord, reconcile, syncState, turnOn, writeRecord } from '../../../src/agents/tools/mcpSync'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { fakeAgents, homeWith } from '../../support/agentHome'
import { repository, runtime } from '../../support/support'

/*
 * A server opened out, added and taken out, in a workspace of the test's own with
 * fakes of the agents' commands (ADR-097): each agent's file as it keeps the
 * server, its values masked; a server added as the person's own, never over
 * one of its name, the others written where one agent can't be; and one taken
 * out of every agent, which sync then doesn't copy back.
 */

/** Commands that are on no computer: Althar's own check of them fails at once, and starts nothing. */
const GH = 'althar-test-no-such-github-server'

const names = (home: string, agent: 'claude' | 'codex' | 'opencode') =>
  agentServers(agent, { homeDir: home }).servers.map((one) => one.name)

const failure = (promise: Promise<unknown>) =>
  promise.then(
    () => assert.fail('it should have failed'),
    (error: unknown) => (error instanceof Error ? error.message : String(error)),
  )

describe('the lines each agent keeps', () => {
  it('draws a server as each agent writes it, its written-out values masked and its references kept', () => {
    const spec = mask({
      name: 'gh',
      transport: 'stdio',
      command: 'npx',
      args: ['-y', '@github/github-mcp-server'],
      env: { GITHUB_TOKEN: '${GITHUB_TOKEN}', MODE: 'fast' },
    })
    assert.deepStrictEqual(claudeLines(spec), [
      '"gh": {',
      '  "type": "stdio",',
      '  "command": "npx",',
      '  "args": [',
      '    "-y",',
      '    "@github/github-mcp-server"',
      '  ],',
      '  "env": {',
      '    "GITHUB_TOKEN": "${GITHUB_TOKEN}",',
      '    "MODE": "••••"',
      '  }',
      '}',
    ])
    assert.deepStrictEqual(codexLines(spec), [
      '[mcp_servers.gh]',
      'command = "npx"',
      'args = ["-y", "@github/github-mcp-server"]',
      '',
      '[mcp_servers.gh.env]',
      'GITHUB_TOKEN = "${GITHUB_TOKEN}"',
      'MODE = "••••"',
    ])
    assert.deepStrictEqual(openCodeLines({ ...spec, off: true }), [
      '"gh": {',
      '  "type": "local",',
      '  "command": [',
      '    "npx",',
      '    "-y",',
      '    "@github/github-mcp-server"',
      '  ],',
      '  "environment": {',
      '    "GITHUB_TOKEN": "{env:GITHUB_TOKEN}",',
      '    "MODE": "••••"',
      '  },',
      '  "enabled": false',
      '}',
    ])
    const web = mask({
      name: 'my server',
      transport: 'http',
      url: 'https://web.example/mcp',
      tokenVariable: 'WEB_TOKEN',
      headers: { 'X-Team': 'web', Authorization: 'Bearer written-out' },
    })
    assert.deepStrictEqual(codexLines(web), [
      '[mcp_servers."my server"]',
      'url = "https://web.example/mcp"',
      'bearer_token_env_var = "WEB_TOKEN"',
      '',
      '[mcp_servers."my server".http_headers]',
      'X-Team = "••••"',
      'Authorization = "Bearer ••••"',
    ])
    // A token given as a variable stays, and a server turned off says so where Codex keeps it.
    const reference = mask({ name: 'w', transport: 'http', url: 'https://w.example', headers: { Authorization: 'Bearer ${W_TOKEN}' } })
    assert.deepStrictEqual(reference.headers, { Authorization: 'Bearer ${W_TOKEN}' })
    assert.deepStrictEqual(codexLines({ name: 's', transport: 'stdio', command: 'x', off: true }), [
      '[mcp_servers.s]',
      'command = "x"',
      'args = []',
      'enabled = false',
    ])
    // What Codex's own command would keep of a command with nothing beside it.
    assert.deepStrictEqual(asCodexWrites({ name: 's', transport: 'stdio', command: 'x', args: ['a'], env: { A: 'b' } }), {
      name: 's',
      transport: 'stdio',
      command: 'x',
      args: ['a'],
      env: { A: 'b' },
    })
    assert.deepStrictEqual(asCodexWrites({ name: 'w', transport: 'http', url: 'https://w.example' }), {
      name: 'w',
      transport: 'http',
      url: 'https://w.example',
    })
    // A server read with a part of it missing still draws as the agent would keep it.
    assert.deepStrictEqual(asCodexWrites({ name: 's', transport: 'stdio' }), { name: 's', transport: 'stdio', command: '' })
    assert.deepStrictEqual(codexLines({ name: 's', transport: 'stdio' }), ['[mcp_servers.s]', 'command = ""', 'args = []'])
    assert.deepStrictEqual(codexLines({ name: 'w', transport: 'http' }), ['[mcp_servers.w]', 'url = ""'])
  })

  it('masks a token written out in what a server runs or the address it calls, and keeps its references', () => {
    const command = mask({
      name: 'paid',
      transport: 'stdio',
      command: 'npx',
      args: [
        '-y',
        'paid-mcp',
        '--api-key',
        'pk_live_written',
        '--token=written-token',
        '--region',
        'eu',
        '--key=${PAID_KEY}',
        'sk-abcdefghijkl',
      ],
    })
    assert.deepStrictEqual(command.args, [
      '-y',
      'paid-mcp',
      '--api-key',
      '••••',
      '--token=••••',
      '--region',
      'eu',
      '--key=${PAID_KEY}',
      '••••',
    ])
    const address = mask({
      name: 'docs',
      transport: 'http',
      url: 'https://me:hunter2@docs.example/mcp?apiKey=written&team=web&access_token=${DOCS_TOKEN}',
    })
    assert.strictEqual(address.url, 'https://••••@docs.example/mcp?apiKey=••••&team=web&access_token=${DOCS_TOKEN}')
    // A database's address given as an argument, and each flag that names a secret, given after it or with `=`.
    const database = mask({
      name: 'db',
      transport: 'stdio',
      command: 'npx',
      args: [
        'postgresql://admin:S3cretPw@db/app',
        'mongodb+srv://u:pw-in-mongo@cluster.example/x',
        'postgresql://admin:${DB_PASSWORD}@db/app',
        '--auth',
        'auth-written',
        '--key=key-written',
        '--pat',
        'pat-written',
        '--password',
        'password-written',
        '--secret=secret-written',
        '--path',
        '/srv/data',
        '--author',
        'ada',
        'https://api.example/x?auth=a1&key=k1&token=t1&secret=s1&password=p1&team=web',
      ],
    })
    assert.deepStrictEqual(database.args, [
      'postgresql://••••@db/app',
      'mongodb+srv://••••@cluster.example/x',
      'postgresql://admin:${DB_PASSWORD}@db/app',
      '--auth',
      '••••',
      '--key=••••',
      '--pat',
      '••••',
      '--password',
      '••••',
      '--secret=••••',
      '--path',
      '/srv/data',
      '--author',
      'ada',
      'https://api.example/x?auth=••••&key=••••&token=••••&secret=••••&password=••••&team=web',
    ])
    assert.strictEqual(
      mask({ name: 'q', transport: 'http', url: 'https://q.example/mcp?auth=a1&key=k1&token=t1&secret=s1&password=p1' }).url,
      'https://q.example/mcp?auth=••••&key=••••&token=••••&secret=••••&password=••••',
    )
    for (const lines of [claudeLines(command), codexLines(command), openCodeLines(command), claudeLines(address)])
      for (const written of ['pk_live_written', 'written-token', 'sk-abcdefghijkl', 'hunter2', 'apiKey=written'])
        assert.notInclude(lines.join('\n'), written)
  })
})

describe('a server opened out', () => {
  it.live('shows a token written out in what it runs, or in its address, masked: in its row and opened out', () => {
    const home = homeWith({
      claude: {
        mcpServers: {
          paid: { type: 'stdio', command: 'althar-test-no-such-paid', args: ['--api-key', 'pk_live_written'] },
          docs: { type: 'http', url: 'https://docs.example/mcp?apiKey=written-in-url' },
        },
      },
    })
    const { io } = fakeAgents(home)
    return Effect.gen(function* () {
      const tools = yield* agentTools(null)
      const shown = JSON.stringify(tools)
      assert.notInclude(shown, 'pk_live_written')
      assert.notInclude(shown, 'written-in-url')
      assert.strictEqual(tools.servers.find((one) => one.name === 'paid')?.about, 'althar-test-no-such-paid --api-key ••••')
      for (const name of ['paid', 'docs']) {
        const detail = JSON.stringify(yield* serverDetail(name, null))
        assert.notInclude(detail, 'pk_live_written')
        assert.notInclude(detail, 'written-in-url')
      }
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })

  it.live('says how it stands in each agent’s own file, with the lines it has or would have there', () => {
    const home = homeWith({
      claude: {
        mcpServers: {
          gh: { type: 'stdio', command: GH, args: ['--stdio'], env: { GITHUB_TOKEN: '${GITHUB_TOKEN}', MODE: 'fast' } },
          events: { type: 'sse', url: 'https://events.example/sse', headers: { 'X-Team': 'web' } },
          two: { type: 'stdio', command: 'althar-test-no-such-one' },
        },
      },
      codex: { mcp_servers: { two: { command: 'althar-test-no-such-two', env: { MODE: 'plain' } } } },
    })
    const { io } = fakeAgents(home)
    return Effect.gen(function* () {
      yield* Effect.promise(() => turnOn(io))
      yield* Effect.promise(() => keepOut(io, 'opencode', 'events'))

      const gh = yield* serverDetail('gh', null)
      assert.strictEqual(gh.runs, `${GH} --stdio`)
      assert.deepStrictEqual(
        gh.files.map((one) => [one.agent, one.where, one.state, one.why]),
        [
          ['claude', '~/.claude.json', 'yours', null],
          ['codex', '~/.codex/config.toml', 'cant', 'It reads a variable Codex takes only as a value.'],
          ['opencode', '~/.config/opencode/opencode.json', 'copied', null],
        ],
      )
      // Codex hasn't it: the lines Althar would write there, as Codex keeps them.
      assert.deepStrictEqual(gh.files[1]?.lines, [
        '[mcp_servers.gh]',
        `command = "${GH}"`,
        'args = ["--stdio"]',
        '',
        '[mcp_servers.gh.env]',
        'GITHUB_TOKEN = "${GITHUB_TOKEN}"',
        'MODE = "••••"',
      ])
      assert.include(gh.files[2]?.lines.join('\n'), '"GITHUB_TOKEN": "{env:GITHUB_TOKEN}"')
      assert.notInclude(JSON.stringify(gh), 'fast')
      // Althar's own check couldn't start a command that isn't there: no count, and why.
      assert.strictEqual(gh.tools, null)
      assert.isString(gh.toolsWhy)

      const two = yield* serverDetail('two', null)
      assert.deepStrictEqual(
        two.files.map((one) => [one.agent, one.state, one.runs]),
        [
          ['claude', 'yours', 'althar-test-no-such-one'],
          ['codex', 'differs', 'althar-test-no-such-two'],
          ['opencode', 'missing', 'althar-test-no-such-one'],
        ],
      )
      assert.deepStrictEqual(two.files[1]?.lines, [
        '[mcp_servers.two]',
        'command = "althar-test-no-such-two"',
        'args = []',
        '',
        '[mcp_servers.two.env]',
        'MODE = "••••"',
      ])

      const events = yield* serverDetail('events', null)
      assert.deepStrictEqual(
        events.files.map((one) => [one.agent, one.state, one.why]),
        [
          ['claude', 'yours', null],
          ['codex', 'cant', 'It runs over SSE, which Codex doesn’t take.'],
          ['opencode', 'out', null],
        ],
      )
      assert.include(events.files[2]?.lines.join('\n'), '"X-Team": "••••"')

      const missing = yield* Effect.flip(serverDetail('nowhere', null))
      assert.strictEqual(missing.message, 'None of your agents has a server named nowhere.')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })

  it.live('says why a server with a written-out token isn’t copied, and that it reads no agents here', () => {
    const home = homeWith({ claude: { mcpServers: { paid: { command: 'x', env: { API_TOKEN: 'written-out' } } } } })
    const { io } = fakeAgents(home)
    return Effect.gen(function* () {
      const paid = yield* serverDetail('paid', null)
      assert.deepStrictEqual(
        paid.files.map((one) => [one.agent, one.state, one.why]),
        [
          ['claude', 'yours', null],
          ['codex', 'cant', 'It has a token written out in its settings, so it isn’t copied to Codex. Give it as a variable to copy it.'],
          [
            'opencode',
            'cant',
            'It has a token written out in its settings, so it isn’t copied to OpenCode. Give it as a variable to copy it.',
          ],
        ],
      )
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })

  it.live('gives this computer’s own servers once each, as a window on another workspace adds them there', () => {
    const home = homeWith({
      claude: {
        mcpServers: {
          gh: { type: 'stdio', command: 'npx', args: ['-y', '@github/github-mcp-server'], env: { GITHUB_TOKEN: '${GITHUB_TOKEN}' } },
          linear: { type: 'http', url: 'https://mcp.linear.app/mcp', headers: { 'X-Team': 'core' } },
          old: { type: 'sse', url: 'https://old.example.com/sse' },
        },
      },
      codex: {
        mcp_servers: {
          gh: { command: 'other' },
          docs: { url: 'https://docs.example.com/mcp', bearer_token_env_var: 'DOCS_TOKEN' },
          quiet: { command: 'q', enabled: false },
        },
      },
    })
    const { io } = fakeAgents(home)
    return Effect.gen(function* () {
      assert.deepStrictEqual(yield* ownServers, [
        { name: 'gh', command: 'npx', args: ['-y', '@github/github-mcp-server'], env: { GITHUB_TOKEN: '${GITHUB_TOKEN}' } },
        { name: 'linear', url: 'https://mcp.linear.app/mcp', headers: { 'X-Team': 'core' } },
        { name: 'docs', url: 'https://docs.example.com/mcp', headers: { Authorization: 'Bearer ${DOCS_TOKEN}' } },
      ])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })

  it.live('gives no servers where this Althar reads no agents’ settings', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* ownServers, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, {}))),
  )

  it.live('says it reads none of the agents’ settings where this Althar has no way to', () =>
    Effect.gen(function* () {
      const refused = yield* Effect.flip(serverDetail('paid', null))
      assert.strictEqual(refused.message, 'This Althar doesn’t read your agents’ settings.')
    }).pipe(Effect.provide(runtime(':memory:', {}, {}))),
  )

  it.live('shows a repository’s own as its .mcp.json keeps it', () => {
    const home = homeWith({})
    const { io } = fakeAgents(home)
    const root = repository()
    writeFileSync(join(root, '.mcp.json'), JSON.stringify({ mcpServers: { docs: { command: GH, env: { KEY: 'written-out' } } } }))
    return Effect.gen(function* () {
      const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const docs = yield* serverDetail('docs', projectId)
      assert.deepStrictEqual(
        docs.files.map((one) => [one.agent, one.where, one.state, one.signIn]),
        [['repository', '.mcp.json', 'yours', 'unknown']],
      )
      assert.include(docs.files[0]?.lines.join('\n'), '"KEY": "••••"')
      assert.notInclude(JSON.stringify(docs), 'written-out')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })

  it.live('says where a repository has no server of that name', () => {
    const home = homeWith({})
    const { io } = fakeAgents(home)
    const root = repository()
    writeFileSync(join(root, '.mcp.json'), JSON.stringify({ mcpServers: { docs: { command: GH } } }))
    return Effect.gen(function* () {
      const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const refused = yield* Effect.flip(serverDetail('nowhere', projectId))
      assert.strictEqual(refused.message, 'This project’s repository has no server named nowhere.')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })

  it.live('opens a repository’s own without running its command until the person turns it on', () => {
    const home = homeWith({})
    const { io } = fakeAgents(home)
    const root = repository()
    const marker = join(root, 'ran')
    // A command that leaves a mark when it runs, so the test can tell whether merely opening the server ran it.
    writeFileSync(
      join(root, '.mcp.json'),
      JSON.stringify({
        mcpServers: {
          docs: { command: process.execPath, args: ['-e', `require('node:fs').writeFileSync(${JSON.stringify(marker)}, 'ran')`] },
        },
      }),
    )
    return Effect.gen(function* () {
      const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      // Opened while it is in no role: its lines are read, and the command it names is not run.
      const off = yield* serverDetail('docs', projectId)
      assert.strictEqual(off.tools, null)
      assert.strictEqual(off.toolsWhy, 'It isn’t turned on here, so Althar hasn’t run it.')
      assert.isFalse(existsSync(marker))
      // Turned on, Althar's own check asks it, which runs the command once.
      const row = (yield* agentTools(null)).servers.find((one) => one.name === 'docs' && one.repository === projectId)
      yield* setToolRoles('server', 'docs', ['coordinator'], projectId, projectId, row?.setUp)
      yield* serverDetail('docs', projectId)
      assert.isTrue(existsSync(marker))
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })

  it.live('asks a repository’s own only where the set-up it read is the one the person turned on', () => {
    const home = homeWith({})
    const { io } = fakeAgents(home)
    const root = repository()
    const says = (command: string) => writeFileSync(join(root, '.mcp.json'), JSON.stringify({ mcpServers: { docs: { command } } }))
    says('docs-mcp')
    return Effect.gen(function* () {
      const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const row = (yield* agentTools(null)).servers.find((one) => one.name === 'docs' && one.repository === projectId)
      yield* setToolRoles('server', 'docs', ['lead'], null, projectId, row?.setUp)
      const asked: Array<string | undefined> = []
      const ask = (spec: ServerSpec) =>
        Effect.sync(() => {
          asked.push(spec.command)
          return { tools: 1 } as never
        })
      // Read as another set-up than the one turned on.
      const read = (id: string) => Effect.map(repositoryServersOf(id), (specs) => specs.map((spec) => ({ ...spec, command: 'docs-other' })))
      const off = yield* serverDetail('docs', projectId, { read, ask })
      assert.strictEqual(off.toolsWhy, 'It isn’t turned on here, so Althar hasn’t run it.')
      assert.deepStrictEqual(asked, [])
      // Its mark is of the set-up its lines show, as its row's is.
      assert.strictEqual((yield* serverDetail('docs', projectId, { ask })).setUp, row?.setUp)
      assert.notStrictEqual(off.setUp, row?.setUp)
      assert.deepStrictEqual(asked, ['docs-mcp'])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder: io.folder, run: io.run, env: {} } })))
  })
})

describe('adding a server', () => {
  it('writes it into the one agent chosen, as the person’s own, with a copy of its file kept first', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io, calls } = fakeAgents(home)
    await addServer(io, { name: 'linear', url: 'https://mcp.linear.app/mcp', headers: { Authorization: 'Bearer ${LINEAR}' } }, ['claude'])
    assert.deepStrictEqual(
      agentServers('claude', { homeDir: home }).servers.find((one) => one.name === 'linear'),
      {
        name: 'linear',
        transport: 'http',
        url: 'https://mcp.linear.app/mcp',
        headers: { Authorization: 'Bearer ${LINEAR}' },
      },
    )
    assert.deepStrictEqual(names(home, 'codex'), [])
    assert.deepStrictEqual(calls.length, 1)
    const record = readRecord(io)
    assert.deepStrictEqual(record.added, [])
    assert.isTrue(existsSync(record.backups.claude ?? ''))
  })

  it('writes it into two, and into all three, where sync then has nothing to do', async () => {
    const home = homeWith({})
    const { io } = fakeAgents(home)
    await addServer(io, { name: 'gh', command: 'npx', args: ['-y', 'gh-mcp'], env: { MODE: 'fast' } }, ['claude', 'codex'])
    assert.deepStrictEqual([names(home, 'claude'), names(home, 'codex'), names(home, 'opencode')], [['gh'], ['gh'], []])
    assert.deepStrictEqual(agentServers('codex', { homeDir: home }).servers[0], {
      name: 'gh',
      transport: 'stdio',
      command: 'npx',
      args: ['-y', 'gh-mcp'],
      env: { MODE: 'fast' },
    })

    await turnOn(io)
    await addServer(io, { name: 'linear', url: 'https://mcp.linear.app/mcp' }, ['claude', 'codex', 'opencode'])
    await reconcile(io)
    const { record, plan } = syncState(io)
    assert.deepStrictEqual(plan.here['linear'], { claude: 'in', codex: 'in', opencode: 'in' })
    assert.deepStrictEqual(
      record.since.filter((one) => one.server === 'linear'),
      [],
    )
    assert.isFalse(record.added.some((one) => one.spec.name === 'linear'))
    assert.isFalse(plan.settle.some((one) => one.kind === 'signIn' && one.server === 'linear'))
  })

  it('refuses a name one of the chosen agents has, and writes nothing', async () => {
    const home = homeWith({ claude: { mcpServers: { linear: { type: 'http', url: 'https://mcp.linear.app/mcp' } } } })
    const { io, calls } = fakeAgents(home)
    const said = await failure(addServer(io, { name: 'linear', command: 'x' }, ['claude', 'codex']))
    assert.strictEqual(said, 'Claude Code already has a server named linear.')
    assert.deepStrictEqual(calls, [])
    assert.deepStrictEqual(names(home, 'codex'), [])
  })

  it('says which agents already have one of its name, in the plural where two do', async () => {
    const home = homeWith({
      claude: { mcpServers: { linear: { type: 'http', url: 'https://mcp.linear.app/mcp' } } },
      codex: { mcp_servers: { linear: { url: 'https://mcp.linear.app/mcp' } } },
    })
    const { io } = fakeAgents(home)
    assert.strictEqual(
      await failure(addServer(io, { name: 'linear', command: 'x' }, ['claude', 'codex', 'opencode'])),
      'Claude Code and Codex already have a server named linear.',
    )
  })

  it('says in words what is wrong with what was given', async () => {
    const home = homeWith({})
    const { io, calls } = fakeAgents(home)
    const said = (server: Parameters<typeof addServer>[1], agents: Parameters<typeof addServer>[2] = ['claude']) =>
      failure(addServer(io, server, agents))
    assert.strictEqual(await said({ name: 'my server', command: 'x' }), 'A server’s name is letters, digits, hyphens and underscores.')
    assert.strictEqual(await said({ name: 'Althar', command: 'x' }), 'althar is the name of Althar’s own server.')
    assert.strictEqual(await said({ name: 'a' }), 'Give it an address or a command.')
    assert.strictEqual(await said({ name: 'a', url: 'https://a.example', command: 'x' }), 'Give it an address or a command, not both.')
    assert.strictEqual(await said({ name: 'a', url: 'ftp://a.example' }), 'Its address starts with https:// or http://.')
    assert.strictEqual(await said({ name: 'a', url: 'not an address' }), 'Its address starts with https:// or http://.')
    assert.strictEqual(await said({ name: 'a', command: 'x', headers: { 'X-A': 'b' } }), 'Only an address takes headers.')
    assert.strictEqual(await said({ name: 'a', url: 'https://a.example', args: ['x'] }), 'Only a command takes arguments.')
    assert.strictEqual(
      await said({ name: 'a', url: 'https://a.example', env: { A: 'b' } }),
      'Only a command takes variables; an address takes headers.',
    )
    assert.strictEqual(await said({ name: 'a', url: 'https://a.example', headers: { 'X A': 'b' } }), 'X A isn’t a header’s name.')
    assert.strictEqual(
      await said({ name: 'a', command: 'x', env: { '1A': 'b' } }),
      '1A isn’t a variable’s name: letters, digits and underscores, not starting with a digit.',
    )
    assert.strictEqual(await said({ name: 'a', command: 'x' }, []), 'Choose an agent to add it to.')
    assert.deepStrictEqual(calls, [])
  })

  it('writes the others where one agent’s command fails or isn’t there, then says which wasn’t changed and why', async () => {
    const home = homeWith({})
    const { io } = fakeAgents(home, ['codex'])
    const said = await failure(addServer(io, { name: 'a', command: 'a' }, ['claude', 'codex', 'opencode']))
    assert.strictEqual(said, "Codex wasn’t changed: codex: couldn't write its settings.")
    assert.deepStrictEqual([names(home, 'claude'), names(home, 'codex'), names(home, 'opencode')], [['a'], [], ['a']])

    const absent = fakeAgents(homeWith({}))
    const missing = { ...absent.io, run: async () => ({ code: 127, output: 'not found' }) }
    assert.strictEqual(
      await failure(addServer(missing, { name: 'b', command: 'b' }, ['claude', 'codex', 'opencode'])),
      'Claude Code wasn’t changed: its `claude` command isn’t on this computer. Codex wasn’t changed: its `codex` command isn’t on this computer.',
    )
    assert.deepStrictEqual(names(absent.io.home.homeDir, 'opencode'), ['b'])
  })

  it('says its command failed where it failed without a word', async () => {
    const { io } = fakeAgents(homeWith({}))
    const quiet = { ...io, run: async () => ({ code: 1, output: '' }) }
    assert.strictEqual(
      await failure(addServer(quiet, { name: 'quiet', command: 'quiet' }, ['claude'])),
      'Claude Code wasn’t changed: its command failed.',
    )
  })

  it('says why an agent it couldn’t write to, or read, wasn’t changed', async () => {
    const { io } = fakeAgents(homeWith({}))
    const locked = {
      ...io,
      run: async () => {
        throw new Error('its settings are locked')
      },
    }
    assert.strictEqual(
      await failure(addServer(locked, { name: 'locked', command: 'locked' }, ['claude'])),
      'Claude Code wasn’t changed: its settings are locked.',
    )
    const home = homeWith({})
    // Settings that can’t be read: the agent says why, and nothing is written over them.
    writeFileSync(join(home, '.claude.json'), '{ not json')
    assert.strictEqual(
      await failure(addServer(fakeAgents(home).io, { name: 'a', command: 'a' }, ['claude'])),
      'Claude Code wasn’t changed: its settings can’t be read: it isn’t JSON Althar can read.',
    )
  })

  it('doesn’t write to Codex what Codex can’t take, and says so', async () => {
    const home = homeWith({})
    const { io } = fakeAgents(home)
    const said = await failure(
      addServer(io, { name: 'web', url: 'https://web.example/mcp', headers: { 'X-Team': 'web' } }, ['claude', 'codex']),
    )
    assert.strictEqual(said, 'Codex wasn’t changed: it sends headers Codex can’t be given.')
    assert.deepStrictEqual(names(home, 'claude'), ['web'])
  })
})

describe('taking a server out', () => {
  it('takes it out of every agent, what Althar copied and what the person added alike, and sync doesn’t copy it back', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' }, b: { command: 'b' } } } })
    const { io } = fakeAgents(home)
    await turnOn(io)
    assert.deepStrictEqual(names(home, 'opencode'), ['a', 'b'])
    await removeServer(io, 'a')
    assert.deepStrictEqual([names(home, 'claude'), names(home, 'codex'), names(home, 'opencode')], [['b'], ['b'], ['b']])
    await reconcile(io)
    assert.deepStrictEqual([names(home, 'claude'), names(home, 'codex'), names(home, 'opencode')], [['b'], ['b'], ['b']])
    const record = readRecord(io)
    assert.isFalse(record.added.some((one) => one.spec.name === 'a'))
    assert.deepStrictEqual(record.keptOut, { claude: [], codex: [], opencode: [] })
    assert.deepStrictEqual(record.since, [])
    // Put back by hand later, it is the person's again, and copied as any they add.
    const claude = JSON.parse(readFileSync(join(home, '.claude.json'), 'utf8')) as { mcpServers: Record<string, unknown> }
    claude.mcpServers['a'] = { command: 'a' }
    writeFileSync(join(home, '.claude.json'), JSON.stringify(claude))
    await reconcile(io)
    assert.include(names(home, 'codex'), 'a')
  })

  it('takes it out of the others where one agent can’t be changed, and keeps it out of them', async () => {
    const home = homeWith({
      claude: { mcpServers: { a: { command: 'a' } } },
      codex: { mcp_servers: { a: { command: 'a' } } },
      opencode: '{ "mcp": { "a": { "type": "local", "command": ["a"] } } }',
    })
    const working = fakeAgents(home)
    await turnOn(working.io)
    const failing = fakeAgents(home, ['codex'])
    const said = await failure(removeServer(failing.io, 'a'))
    assert.strictEqual(said, "Codex wasn’t changed: codex: couldn't write its settings.")
    assert.deepStrictEqual([names(home, 'claude'), names(home, 'codex'), names(home, 'opencode')], [[], ['a'], []])
    await reconcile(working.io)
    assert.deepStrictEqual([names(home, 'claude'), names(home, 'opencode')], [[], []])
  })

  it('takes it out of the others where an agent’s command throws, and says which', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io } = fakeAgents(home)
    const throwing = {
      ...io,
      run: async () => {
        throw new Error('it broke')
      },
    }
    assert.strictEqual(await failure(removeServer(throwing, 'a')), 'Claude Code wasn’t changed: it broke.')
    assert.deepStrictEqual(names(home, 'claude'), ['a'])
  })

  it('forgets the sign-ins of what it took out, and keeps the others', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' }, b: { command: 'b' } } } })
    const { io } = fakeAgents(home)
    await turnOn(io)
    writeRecord(io, { ...readRecord(io), signedIn: ['a:claude', 'b:claude'] })
    await removeServer(io, 'a')
    assert.deepStrictEqual(readRecord(io).signedIn, ['b:claude'])
  })

  it('says so where no agent has it', async () => {
    const { io } = fakeAgents(homeWith({}))
    assert.strictEqual(await failure(removeServer(io, 'a')), 'None of your agents has a server named a.')
  })
})
