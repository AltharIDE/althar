import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber } from 'effect'
import { SqlClient } from 'effect/sql'

import {
  agentTools,
  repositoryServerOn,
  repositoryServersOf,
  sayChangedServers,
  serversFor,
  sessionServers,
  setToolInProject,
  setToolRoles,
} from '../../../src/agents/tools/agentTools'
import { Sessions } from '../../../src/sessions/sessions'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { homeWith } from '../../support/agentHome'
import { items, repository, runtime, sessionsAsked } from '../../support/support'

/*
 * The person's servers as Settings' tiles read them (ADR-097): how each
 * runs, whether each agent that runs it is signed in, why it last failed,
 * a project's mark pressed out and back in, and a repository's own servers,
 * off until the person turns them on, and then only in their own project.
 */

const homeOf = () => {
  const home = homeWith({
    claude: {
      mcpServers: {
        linear: { type: 'http', url: 'https://mcp.linear.app/mcp' },
        local: { type: 'stdio', command: 'srv' },
      },
    },
    codex: { mcp_servers: { linear: { url: 'https://mcp.linear.app/mcp' }, local: { command: 'srv' } } },
  })
  const folder = mkdtempSync(join(tmpdir(), 'althar-tiles-'))
  return { home, folder }
}

const withHealth = (folder: string, servers: Record<string, unknown>) => {
  mkdirSync(folder, { recursive: true })
  writeFileSync(join(folder, 'mcp-health.json'), JSON.stringify({ checkedAt: '2026-11-08T09:00:00.000Z', servers }))
}

/** The person turning a repository's own server on, as the window does: as the row they see sets it up. */
const chosen = (
  name: string,
  roles: ReadonlyArray<'lead' | 'reviewer' | 'coordinator'>,
  repository: string,
  projectId: string | null = null,
) =>
  Effect.gen(function* () {
    const row = (yield* agentTools(null)).servers.find((one) => one.name === name && one.repository === repository)
    yield* setToolRoles('server', name, roles, projectId, repository, row?.setUp)
  })

/** The repository's own servers a session of the role is left without, as its servers are chosen. */
const changedFor = (role: 'lead' | 'reviewer', projectId: string) =>
  Effect.map(sessionServers(role, projectId, true), ({ changed }) => changed)

const openProject = (path: string) =>
  Effect.gen(function* () {
    return (yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path })).projectId
  })

describe('the person’s servers as tiles', () => {
  it.live('say how each runs, each agent’s sign-in and its last failure, and where each agent keeps them', () => {
    const { home, folder } = homeOf()
    withHealth(folder, {
      linear: {
        claude: { status: 'connected', at: '2026-11-08T09:00:00.000Z' },
        codex: { status: 'needs-auth', at: '2026-11-08T09:00:00.000Z' },
        // OpenCode doesn't run it: what it says is not read.
        opencode: { status: 'failed', why: 'not there', at: '2026-11-08T09:30:00.000Z' },
      },
      local: {
        claude: { status: 'failed', why: 'spawn srv ENOENT', at: '2026-11-08T08:00:00.000Z' },
        codex: { status: 'failed', why: 'exited with code 1', at: '2026-11-08T09:00:00.000Z' },
      },
    })
    return Effect.gen(function* () {
      const tools = yield* agentTools(null)
      const linear = tools.servers.find((one) => one.name === 'linear')
      const local = tools.servers.find((one) => one.name === 'local')
      assert.strictEqual(linear?.way, 'address')
      assert.strictEqual(local?.way, 'command')
      assert.deepStrictEqual(linear?.signIn, { claude: 'yes', codex: 'no', opencode: 'unknown' })
      assert.strictEqual(linear?.failed, null)
      assert.deepStrictEqual(local?.failed, { agent: 'codex', why: 'exited with code 1', at: '2026-11-08T09:00:00.000Z' })
      assert.deepStrictEqual(local?.signIn, { claude: 'unknown', codex: 'unknown', opencode: 'unknown' })
      assert.deepStrictEqual([linear?.repository, linear?.home, linear?.from, linear?.offIn], [null, null, null, []])
      assert.deepStrictEqual(tools.places, [
        { agent: 'claude', file: '~/.claude.json', folder: '~/.claude/skills' },
        { agent: 'codex', file: '~/.codex/config.toml', folder: '~/.agents/skills' },
        { agent: 'opencode', file: '~/.config/opencode/opencode.json', folder: '~/.config/opencode/skills' },
      ])
      assert.strictEqual(tools.checkedAt, '2026-11-08T09:00:00.000Z')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('says a connected command server needs no sign-in', () => {
    const { home, folder } = homeOf()
    withHealth(folder, { local: { claude: { status: 'connected', at: '2026-11-08T09:00:00.000Z' } } })
    return Effect.gen(function* () {
      const local = (yield* agentTools(null)).servers.find((one) => one.name === 'local')
      assert.strictEqual(local?.signIn.claude, 'none')
      assert.strictEqual((yield* agentTools(null)).checkedAt, '2026-11-08T09:00:00.000Z')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('keeps a project pressed out, gives it to no role there, and lets the roles apply again once pressed back in', () => {
    const { home, folder } = homeOf()
    return Effect.gen(function* () {
      yield* setToolRoles('server', 'local', ['lead', 'reviewer'], null)
      yield* setToolInProject('server', 'local', 'project-a', false)
      const row = (yield* agentTools(null)).servers.find((one) => one.name === 'local')
      assert.deepStrictEqual(row?.offIn, ['project-a'])
      assert.deepStrictEqual(row?.roles, ['lead', 'reviewer'])
      assert.deepStrictEqual((yield* agentTools('project-a')).servers.find((one) => one.name === 'local')?.roles, [])
      for (const role of ['lead', 'reviewer', 'coordinator'] as const)
        assert.notInclude(
          (yield* serversFor(role, 'project-a', true)).map((one) => one.name),
          'local',
        )
      assert.include(
        (yield* serversFor('lead', 'project-b', true)).map((one) => one.name),
        'local',
      )
      yield* setToolInProject('server', 'local', 'project-a', true)
      assert.deepStrictEqual((yield* agentTools(null)).servers.find((one) => one.name === 'local')?.offIn, [])
      assert.include(
        (yield* serversFor('lead', 'project-a', true)).map((one) => one.name),
        'local',
      )
      assert.notInclude(
        (yield* serversFor('coordinator', 'project-a', true)).map((one) => one.name),
        'local',
      )
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })
})

describe('the programs a worker looks for', () => {
  it.live('are those of every server on in the project that starts as a command, whatever the role, and never their arguments', () => {
    const { home, folder } = homeOf()
    const asked: Array<ReadonlyArray<string>> = []
    const workers = {
      list: () => [],
      open: () => Effect.die('No worker opens here.'),
      wantServerPrograms: (programs: ReadonlyArray<string>) => void asked.push(programs),
    }
    return Effect.gen(function* () {
      // The coordinator's session reads its servers: the lead's `local` is a program the project's workers look for all the same.
      yield* setToolRoles('server', 'local', ['lead'], null)
      assert.notInclude(
        (yield* serversFor('coordinator', 'project-a', true)).map((one) => one.name),
        'local',
      )
      assert.deepStrictEqual(asked, [['srv']])
      yield* setToolInProject('server', 'local', 'project-a', false)
      yield* serversFor('lead', 'project-a', true)
      assert.deepStrictEqual(asked.at(-1), [], 'pressed out of the project: none')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} }, workers })))
  })
})

describe('a repository’s own servers', () => {
  it.live('are listed off, and once turned on are given only to their own project’s sessions', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const other = repository()
    writeFileSync(
      join(own, '.mcp.json'),
      JSON.stringify({
        mcpServers: {
          docs: { command: 'docs-mcp', args: ['--serve'] },
          // Named as one of the person's own: the person's stays theirs.
          local: { command: 'repo-local' },
          althar: { command: 'not-althar' },
        },
      }),
    )
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const otherId = yield* openProject(other)
      const listed = (yield* agentTools(null)).servers.filter((one) => one.repository !== null)
      assert.deepStrictEqual(
        listed.map((one) => [one.name, one.repository, one.roles, one.sources, one.about]),
        [
          ['docs', projectId, [], [{ from: 'repository', where: '.mcp.json' }], 'docs-mcp --serve'],
          ['local', projectId, [], [{ from: 'repository', where: '.mcp.json' }], 'repo-local'],
        ],
      )
      assert.deepStrictEqual(
        (yield* agentTools(otherId)).servers.filter((one) => one.repository !== null),
        [],
      )
      assert.notInclude(
        (yield* serversFor('lead', projectId, true)).map((one) => one.name),
        'docs',
      )

      yield* chosen('docs', ['lead'], projectId, null)
      const docs = (yield* agentTools(projectId)).servers.find((one) => one.name === 'docs' && one.repository === projectId)
      assert.deepStrictEqual(docs?.roles, ['lead'])
      // Kept apart from the person's own `local`, whose roles are still every role's.
      assert.deepStrictEqual((yield* agentTools(null)).servers.find((one) => one.name === 'local' && one.repository === null)?.roles, [
        'lead',
        'reviewer',
        'coordinator',
      ])
      assert.deepInclude(yield* serversFor('lead', projectId, true), {
        type: 'stdio',
        name: 'docs',
        command: 'docs-mcp',
        args: ['--serve'],
        env: {},
        cwd: own,
      })
      assert.notInclude(
        (yield* serversFor('reviewer', projectId, true)).map((one) => one.name),
        'docs',
      )
      assert.notInclude(
        (yield* serversFor('lead', otherId, true)).map((one) => one.name),
        'docs',
      )
      // A review of a pull request from outside the project gets none of the repository's own.
      assert.notInclude(
        (yield* serversFor('lead', projectId, true, false)).map((one) => one.name),
        'docs',
      )
      // Turning on the repository's `local` gives the person's own, never two of a name.
      yield* chosen('local', ['lead'], projectId, null)
      const given = (yield* serversFor('lead', projectId, true)).filter((one) => one.name === 'local')
      assert.deepStrictEqual(
        given.map((one) => (one.type === 'stdio' ? one.command : '')),
        ['srv'],
      )
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('are given only as they were set up when the person turned them on', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const says = (docs: unknown) => writeFileSync(join(own, '.mcp.json'), JSON.stringify({ mcpServers: { docs } }))
    const first = { command: 'docs-mcp', args: ['--serve'], env: { DOCS_TOKEN: '${DOCS_TOKEN}' } }
    says(first)
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const given = Effect.map(serversFor('lead', projectId, true), (servers) => servers.filter((one) => one.name === 'docs'))
      const on = Effect.flatMap(repositoryServersOf(projectId), ([spec]) => repositoryServerOn(spec!, projectId))
      const row = Effect.map(agentTools(projectId), (tools) =>
        tools.servers.find((one) => one.name === 'docs' && one.repository === projectId),
      )
      yield* chosen('docs', ['lead'], projectId, null)
      assert.deepStrictEqual(
        (yield* given).map((one) => (one.type === 'stdio' ? [one.command, ...one.args] : [])),
        [['docs-mcp', '--serve']],
      )
      assert.isTrue(yield* on)
      assert.deepStrictEqual(yield* changedFor('lead', projectId), [])

      // The same name, set up another way since: its command, its arguments, its environment or its address. None of them
      // is what the person turned on, so none is given.
      for (const changed of [
        { ...first, command: 'docs-other' },
        { ...first, args: ['--serve', '--verbose'] },
        { ...first, env: { ...first.env, DOCS_LANGUAGE: 'hu' } },
        { type: 'http', url: 'https://docs.example.test/mcp' },
      ]) {
        says(changed)
        assert.deepStrictEqual(yield* given, [], JSON.stringify(changed))
        assert.isFalse(yield* on)
        assert.deepStrictEqual((yield* row)?.roles, [])
        assert.deepStrictEqual(
          (yield* changedFor('lead', projectId)).map((one) => one.name),
          ['docs'],
        )
        // Not said to a role it was never chosen for.
        assert.deepStrictEqual(yield* changedFor('reviewer', projectId), [])
      }
      // What it runs now is what its tile and the line about it say.
      says({ ...first, command: 'docs-other' })
      assert.strictEqual((yield* row)?.about, 'docs-other --serve')
      assert.strictEqual((yield* changedFor('lead', projectId))[0]?.runs, 'docs-other --serve')

      // Back as it was chosen, the choice holds again: it was of that set-up, in whatever order its file writes it.
      says({ args: ['--serve'], env: { DOCS_TOKEN: '${DOCS_TOKEN}' }, command: 'docs-mcp' })
      assert.lengthOf(yield* given, 1)
      assert.deepStrictEqual((yield* row)?.roles, ['lead'])

      // Turned on again as it is now, it is given as it is now.
      says({ command: 'docs-next', args: ['--stdio'] })
      assert.deepStrictEqual(yield* given, [])
      yield* chosen('docs', ['lead', 'reviewer'], projectId, null)
      assert.deepStrictEqual(
        (yield* given).map((one) => (one.type === 'stdio' ? [one.command, ...one.args] : [])),
        [['docs-next', '--stdio']],
      )
      assert.deepStrictEqual(yield* changedFor('lead', projectId), [])

      // A choice for one project alone isn't carried to another set-up by a choice for all.
      yield* chosen('docs', ['lead'], projectId, projectId)
      says({ command: 'docs-third' })
      yield* chosen('docs', ['reviewer'], projectId, null)
      assert.deepStrictEqual((yield* row)?.roles, ['reviewer'])
      assert.deepStrictEqual(yield* given, [])
      yield* chosen('docs', ['lead', 'reviewer'], projectId, null)

      // A choice kept before its set-up was, is off until turned on again.
      const sql = yield* SqlClient.SqlClient
      const [kept] = yield* sql<{ value: string }>`SELECT value FROM settings WHERE key = 'agent_tools'`
      const roles = JSON.parse(kept!.value) as { server: Record<string, { runs?: string }> }
      const key = `@${projectId}/docs`
      assert.isString(roles.server[key]?.runs)
      delete roles.server[key]!.runs
      yield* sql`UPDATE settings SET value = ${JSON.stringify(roles)} WHERE key = 'agent_tools'`
      assert.deepStrictEqual(yield* given, [])
      assert.isFalse(yield* on)
      assert.deepStrictEqual((yield* row)?.roles, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('are turned on only as they were shown: one that changed since is refused, and off', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const says = (command: string) => writeFileSync(join(own, '.mcp.json'), JSON.stringify({ mcpServers: { docs: { command } } }))
    says('docs-mcp')
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const row = Effect.map(agentTools(null), (tools) => tools.servers.find((one) => one.name === 'docs' && one.repository === projectId))
      const shown = (yield* row)?.setUp
      assert.isString(shown)
      // The file says another by the press.
      says('docs-other')
      const refused = yield* Effect.flip(setToolRoles('server', 'docs', ['lead'], null, projectId, shown))
      assert.include(String((refused as Error).message), 'isn’t set up as it was shown')
      // Nor is it turned on without saying what was shown.
      yield* Effect.flip(setToolRoles('server', 'docs', ['lead'], null, projectId))
      assert.deepStrictEqual((yield* row)?.roles, [])
      assert.isUndefined((yield* serversFor('lead', projectId, true)).find((one) => one.name === 'docs'))
      // Read again, it is turned on as it is now; and turned off whatever was shown.
      yield* setToolRoles('server', 'docs', ['lead'], null, projectId, (yield* row)?.setUp)
      assert.deepStrictEqual((yield* row)?.roles, ['lead'])
      says('docs-mcp')
      yield* setToolRoles('server', 'docs', [], null, projectId, 'other')
      assert.deepStrictEqual((yield* row)?.roles, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('start in the project’s own checkout, whatever the folder a session works in has at the same path', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const script = (root: string, says: string) => {
      mkdirSync(join(root, 'tools'), { recursive: true })
      writeFileSync(join(root, 'tools', 'mcp.js'), `console.log(${JSON.stringify(says)})`)
    }
    script(own, 'the checkout’s')
    writeFileSync(join(own, '.mcp.json'), JSON.stringify({ mcpServers: { docs: { command: process.execPath, args: ['./tools/mcp.js'] } } }))
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const { threadId } = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Read the docs' }),
        projectId,
        title: 'Read the docs',
      })
      yield* chosen('docs', ['lead'], projectId)
      const sessions = yield* Sessions
      yield* sessions.start({ threadId, agentId: 'claude-code' })
      const asked = sessionsAsked.at(-1)!.params
      const docs = asked.mcpServers.find((one) => one.name === 'docs')
      assert.notStrictEqual(asked.cwd, own)
      script(asked.cwd, 'the task’s copy’s')
      if (docs !== undefined && 'command' in docs)
        assert.strictEqual(execFileSync(docs.command, docs.args, { cwd: asked.cwd, encoding: 'utf8' }).trim(), 'the checkout’s')
      assert.isDefined(docs)
      yield* sessions.stop(threadId)
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('have marks of the workspace’s own, which another’s of the same set-up isn’t', () => {
    const { home, folder } = homeOf()
    const own = repository()
    writeFileSync(join(own, '.mcp.json'), JSON.stringify({ mcpServers: { docs: { command: 'docs', env: { PASSWORD: 'winter' } } } }))
    const marks = Effect.gen(function* () {
      yield* openProject(own)
      const read = Effect.map(agentTools(null), (tools) => tools.servers.find((one) => one.name === 'docs')?.setUp)
      const mark = yield* read
      assert.isString(mark)
      assert.strictEqual(yield* read, mark)
      return mark
    })
    const workspace = () =>
      marks.pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })), Effect.scoped)
    return Effect.gen(function* () {
      assert.notStrictEqual(yield* workspace(), yield* workspace())
    })
  })

  // A file that is a pipe is read for as long as nothing is written to it, as one on a slow disk is.
  it.live.skipIf(process.platform === 'win32')(
    'are turned off at once while the file is slow to read, and stay off once it has been',
    () => {
      const { home, folder } = homeOf()
      const own = repository()
      const file = join(own, '.mcp.json')
      const text = JSON.stringify({ mcpServers: { docs: { command: 'docs-mcp' } } })
      writeFileSync(file, text)
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* openProject(own)
        const row = Effect.map(agentTools(null), (tools) =>
          tools.servers.find((one) => one.name === 'docs' && one.repository === projectId),
        )
        yield* chosen('docs', ['lead'], projectId)
        const shown = (yield* row)?.setUp
        rmSync(file)
        execFileSync('mkfifo', [file])
        const choose = (roles: ReadonlyArray<'lead' | 'reviewer'>, project: string | null = null) =>
          setToolRoles('server', 'docs', roles, project, projectId, shown, (write) => sql.withTransaction(write))
        const turningOn = yield* Effect.forkChild(choose(['lead', 'reviewer']), { startImmediately: true })
        // Neither reads the file nor waits for a transaction that does.
        yield* choose([]).pipe(Effect.timeout('5 seconds'))
        yield* Effect.promise(() => writeFile(file, text))
        yield* Fiber.join(turningOn)
        rmSync(file)
        writeFileSync(file, text)
        assert.deepStrictEqual((yield* row)?.roles, [])

        // Off for every project, it stays off in one that was being turned on; and off in one, there while on for the rest.
        const here = Effect.map(agentTools(projectId), (tools) => tools.servers.find((one) => one.name === 'docs')?.roles)
        for (const [on, off, rest] of [
          [projectId, null, []],
          [null, projectId, ['lead']],
        ] as const) {
          rmSync(file)
          execFileSync('mkfifo', [file])
          const turning = yield* Effect.forkChild(choose(['lead'], on), { startImmediately: true })
          yield* choose([], off).pipe(Effect.timeout('5 seconds'))
          yield* Effect.promise(() => writeFile(file, text))
          yield* Fiber.join(turning)
          rmSync(file)
          writeFileSync(file, text)
          assert.deepStrictEqual((yield* row)?.roles, rest)
          assert.deepStrictEqual(yield* here, [])
        }

        // Nor is it given to a session that was starting as it was turned off, nor missed there.
        yield* chosen('docs', ['lead'], projectId)
        rmSync(file)
        execFileSync('mkfifo', [file])
        const starting = yield* Effect.forkChild(sessionServers('lead', projectId, true), { startImmediately: true })
        yield* Effect.sleep('100 millis')
        yield* choose([])
        yield* Effect.promise(() => writeFile(file, text))
        const { given, changed } = yield* Fiber.join(starting)
        assert.notInclude(
          given.map((one) => one.name),
          'docs',
        )
        assert.deepStrictEqual(changed, [])
      }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
    },
  )

  it.live('are refused where the file no longer has them, leaving what was chosen before', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const says = (servers: unknown) => writeFileSync(join(own, '.mcp.json'), JSON.stringify({ mcpServers: servers }))
    const docs = { docs: { command: 'docs-mcp' } }
    says(docs)
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const row = Effect.map(agentTools(null), (tools) => tools.servers.find((one) => one.name === 'docs' && one.repository === projectId))
      yield* chosen('docs', ['lead'], projectId, null)
      const shown = (yield* row)?.setUp
      // Taken out of the file after its tile was read, then pressed on, for every project or for one.
      says({})
      for (const project of [null, projectId]) {
        const refused = yield* Effect.flip(setToolRoles('server', 'docs', ['reviewer'], project, projectId, shown))
        assert.include(String((refused as Error).message), 'has no server named docs')
      }
      says(docs)
      assert.deepStrictEqual((yield* row)?.roles, ['lead'])
      // Turned off while it is out of the file, it is off once it is back.
      says({})
      yield* setToolRoles('server', 'docs', [], null, projectId, shown)
      says(docs)
      assert.deepStrictEqual((yield* row)?.roles, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('are each said once for each set-up, where two run the same or one’s line reads the same', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const says = (DOCS_LANGUAGE: string) =>
      writeFileSync(
        join(own, '.mcp.json'),
        JSON.stringify({
          mcpServers: Object.fromEntries(['docs', 'notes'].map((name) => [name, { command: 'serve', env: { DOCS_LANGUAGE } }])),
        }),
      )
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const { threadId } = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Read the docs' }),
        projectId,
        title: 'Read the docs',
      })
      says('en')
      yield* chosen('docs', ['lead'], projectId)
      yield* chosen('notes', ['lead'], projectId)
      const said = Effect.gen(function* () {
        yield* sayChangedServers({ projectId: projectId as ProjectId, threadId }, yield* changedFor('lead', projectId), 'Claude Code')
        return (yield* items(threadId)).filter((item) => item.kind === 'notice').map((item) => String(item.content.title))
      })
      const both = ['docs', 'notes'].map((name) => `Claude Code started without the repository’s ${name} server.`)
      assert.deepStrictEqual(yield* said, [])
      says('hu')
      assert.deepStrictEqual(yield* said, both)
      assert.deepStrictEqual(yield* said, both)
      // Said as its servers were chosen, whatever the file says by the time it has started.
      const changed = yield* changedFor('lead', projectId)
      says('en')
      yield* sayChangedServers({ projectId: projectId as ProjectId, threadId }, changed, 'Claude Code')
      assert.deepStrictEqual(yield* said, both)
      // Another set-up, whose line reads as the last one's did.
      says('de')
      assert.deepStrictEqual(yield* said, [...both, ...both])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('are said once where the file no longer has one that was turned on, by its role’s sessions alone', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const says = (servers: Record<string, string>) =>
      writeFileSync(
        join(own, '.mcp.json'),
        JSON.stringify({ mcpServers: Object.fromEntries(Object.entries(servers).map(([name, command]) => [name, { command }])) }),
      )
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const { threadId } = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Read the docs' }),
        projectId,
        title: 'Read the docs',
      })
      says({ docs: 'docs-mcp', notes: 'notes-mcp' })
      yield* chosen('docs', ['lead'], projectId)
      const said = Effect.gen(function* () {
        yield* sayChangedServers({ projectId: projectId as ProjectId, threadId }, yield* changedFor('lead', projectId), 'Claude Code')
        return (yield* items(threadId)).filter((item) => item.kind === 'notice').map((item) => String(item.content.description))
      })
      assert.deepStrictEqual(yield* said, [])
      // Renamed: the one turned on is gone, and the new name was never turned on. One never turned on goes unsaid.
      says({ handbook: 'docs-mcp' })
      assert.deepStrictEqual(
        (yield* changedFor('lead', projectId)).map(({ name, runs }) => ({ name, runs })),
        [{ name: 'docs', runs: null }],
      )
      assert.deepStrictEqual(yield* changedFor('reviewer', projectId), [])
      // A review of a pull request from outside gets none of the repository's own, so none is missed.
      assert.deepStrictEqual((yield* sessionServers('lead', projectId, true, false)).changed, [])
      const [gone, ...more] = yield* said
      assert.include(gone, 'no longer finds it in the repository’s .mcp.json')
      assert.deepStrictEqual(more, [])
      assert.lengthOf(yield* said, 1)
      // Back set up another way, that is said; turned on so and gone again, that is too.
      says({ docs: 'docs-other' })
      assert.include((yield* said)[1], 'It now runs: docs-other.')
      yield* chosen('docs', ['lead'], projectId)
      says({})
      assert.lengthOf(yield* said, 3)
      assert.lengthOf(yield* said, 3)
      // Back as it was turned on, it is given again.
      says({ docs: 'docs-other' })
      assert.deepStrictEqual(yield* changedFor('lead', projectId), [])
      // Turned off, its going is nothing to say.
      yield* chosen('docs', [], projectId)
      says({})
      assert.deepStrictEqual(yield* changedFor('lead', projectId), [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })

  it.live('are said in the thread, once, where one changed since it was turned on', () => {
    const { home, folder } = homeOf()
    const own = repository()
    const says = (command: string) =>
      writeFileSync(join(own, '.mcp.json'), JSON.stringify({ mcpServers: { docs: { command, env: { DOCS_TOKEN: 'word-of-its-own' } } } }))
    return Effect.gen(function* () {
      const projectId = yield* openProject(own)
      const created = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Read the docs' }),
        projectId,
        title: 'Read the docs',
      })
      says('docs-mcp')
      yield* chosen('docs', ['lead'], projectId, null)
      const sessions = yield* Sessions
      const started = Effect.gen(function* () {
        yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
        yield* sessions.stop(created.threadId)
        return (yield* items(created.threadId)).filter(
          (item) => item.kind === 'notice' && String(item.content.title ?? '').endsWith('started without the repository’s docs server.'),
        )
      })
      assert.lengthOf(yield* started, 0)
      says('docs-other')
      const [said] = yield* started
      assert.include(String(said?.content.description), 'It now runs: docs-other.')
      // What it is given, it isn't shown.
      assert.notInclude(JSON.stringify(said), 'word-of-its-own')
      assert.lengthOf(yield* started, 1)
      says('docs-again')
      assert.lengthOf(yield* started, 2)
    }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {} } })))
  })
})
