import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import { agents as registry, type PermissionRequest } from '@althar/provider-adapters'
import { codexLikeMeanings, fakeAgentMain } from '@althar/provider-adapters/testing'
import { Ids } from '@althar/domain'
import { afterEach, assert, describe, it, vi } from '@effect/vitest'
import { Effect, Layer, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Permissions } from '../../../src/policy/permissions/permissions'
import { Policies } from '../../../src/policy/policies'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Agents } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { callTool, definition, fakeConnectors, HOST, hosted, runtime, task, turns, until } from '../../support/support'

/*
 * What Claude Code's process has in its environment where Althar itself starts it: the coordinator, a task's lead, the
 * permission judge and the lead of a review of someone else's pull request, each by its own way in. The launch is the
 * registry's whole; only the program is a stand-in, which writes down its telemetry variables and then answers as the
 * fake agent. The coordinator, the judge and the review's lead load no settings file, so what they are given is all
 * they have.
 */

const OFF = { DISABLE_TELEMETRY: '1', DISABLE_ERROR_REPORTING: '1', CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY: '1' }
const WIDER = 'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC'

afterEach(() => vi.unstubAllEnvs())

/** The runtime with the registry's Claude Code, sending or not, and what each of its processes was started with. */
const recording = (sends: boolean, more: Parameters<typeof runtime>[2] = {}) => {
  const aside = mkdtempSync(join(tmpdir(), 'althar-telemetry-starts-'))
  const [main, kept] = [join(aside, 'main.ts'), join(aside, 'started')]
  const names = JSON.stringify([...Object.keys(OFF), WIDER, 'DO_NOT_TRACK'])
  writeFileSync(
    main,
    `import { appendFileSync } from 'node:fs'
const env = Object.fromEntries(${names}.flatMap((name) => (process.env[name] === undefined ? [] : [[name, process.env[name]]])))
appendFileSync(${JSON.stringify(kept)}, JSON.stringify({ way: process.argv[2], env }) + '\\n')
await import(${JSON.stringify(fakeAgentMain)})
`,
  )
  const [claude] = Agents.fromRegistry(undefined, undefined, undefined, undefined, () => sends).list.filter(
    (one) => one.definition.id === 'claude-code',
  )
  const agents = Layer.succeed(
    Agents,
    Agents.from([
      {
        definition: definition('claude-code'),
        transport: (cwd, env, options) => {
          const real = claude?.transport(cwd, env, options)
          if (real?._tag !== 'Process') throw new Error('Claude Code runs as a process')
          const way = basename(cwd).startsWith('althar-permission-')
            ? 'judge'
            : basename(cwd).startsWith('althar-models-')
              ? 'models'
              : options?.untrusted === true
                ? 'review'
                : (env?.ALTHAR_WORKER ?? 'unknown')
          return { ...real, spec: { ...real.spec, command: 'bun', args: [main, way] } }
        },
      },
    ]),
  )
  const started = (): ReadonlyArray<{ readonly way: string; readonly env: Readonly<Record<string, string>> }> =>
    existsSync(kept)
      ? readFileSync(kept, 'utf8')
          .trim()
          .split('\n')
          .map((line) => JSON.parse(line) as { way: string; env: Record<string, string> })
      : []
  return { layer: Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { ...more, agents }))), started }
}

const request: PermissionRequest = {
  sessionId: 'provider-session',
  toolCallId: 'judged-call',
  title: 'npm test',
  kind: 'execute',
  paths: [],
  rawInput: { command: 'npm test' },
  options: [{ optionId: 'decline', name: 'Deny', kind: 'reject_once' }],
}

/** The coordinator, a task's lead and the judge, each started as Althar starts it; what each had, by which it is. */
const eachStarted = (started: ReturnType<typeof recording>['started']) =>
  Effect.gen(function* () {
    const { project, task: created } = yield* task('Run the checkout tests')
    const instance = yield* Instance
    const sessions = yield* Sessions
    const policy = { permissions: 'coordinator', allowEverything: false, alwaysAsk: [] } as const
    yield* (yield* Policies).set(project.projectId, policy, instance.personId)
    const coordinator = yield* sessions.start({ threadId: project.coordinatorThreadId, agentId: 'claude-code', model: 'small' })
    const lead = yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code', model: 'large' })
    yield* until(turns(created.threadId), (rows) => rows.length > 0 && rows.every((row) => row.state === 'completed'))
    yield* Effect.forkChild(
      (yield* Permissions).decide(
        {
          projectId: Schema.decodeUnknownSync(Ids.project.schema)(project.projectId),
          threadId: created.threadId,
          taskId: created.taskId,
          sessionId: lead,
          meanings: codexLikeMeanings,
          rules: { role: 'task', context: { worktree: tmpdir(), defaultBranch: 'main', taskBranch: 'althar/retry' } },
        },
        request,
      ),
    )
    const of = (way: string) => started().find((one) => one.way === way)?.env
    yield* until(Effect.sync(started), (all) => [coordinator, lead, 'judge'].every((way) => all.some((one) => one.way === way)))
    return { coordinator: of(coordinator), lead: of(lead), judge: of('judge') }
  })

/** The person's shell and Claude Code's settings file, each with what it says of its telemetry. */
const said = (shell: Readonly<Record<string, string>>, file: Readonly<Record<string, string>>) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-claude-home-'))
  writeFileSync(join(home, 'settings.json'), JSON.stringify({ env: file }))
  for (const name of [...Object.keys(OFF), WIDER, 'DO_NOT_TRACK']) vi.stubEnv(name, undefined)
  for (const [name, value] of Object.entries({ ...shell, CLAUDE_CONFIG_DIR: home })) vi.stubEnv(name, value)
}

describe('Claude Code’s telemetry in the processes Althar starts', () => {
  it('is only what the start says for the coordinator, a review’s lead and the judge, which load no settings file', () => {
    const { permissionJudge, sessionMeta } = registry['claude-code']
    const contained = sessionMeta?.('reader', { contained: { folder: tmpdir(), reads: { allowed: [], denied: [] } } })
    for (const meta of [contained, sessionMeta?.('reader', { untrusted: true }), permissionJudge?.sessionMeta])
      assert.include(JSON.stringify(meta), '"settingSources":[]')
  })

  it.live('is off for the coordinator, a lead and the judge, though the shell and the settings file say otherwise', () => {
    said({ DISABLE_TELEMETRY: '0' }, { DISABLE_ERROR_REPORTING: '0' })
    const { layer, started } = recording(false)
    return Effect.gen(function* () {
      for (const [way, env] of Object.entries(yield* eachStarted(started))) assert.deepInclude(env, OFF, way)
    }).pipe(Effect.provide(layer))
  })

  it.live('stays off by the stricter of the shell and the settings file once the person turned it on', () => {
    said({ DISABLE_TELEMETRY: '1', DISABLE_ERROR_REPORTING: '0', [WIDER]: '1' }, { DISABLE_TELEMETRY: '0', DISABLE_ERROR_REPORTING: '1' })
    const { layer, started } = recording(true)
    return Effect.gen(function* () {
      for (const [way, env] of Object.entries(yield* eachStarted(started)))
        assert.deepStrictEqual(env, { DISABLE_TELEMETRY: '1', DISABLE_ERROR_REPORTING: '1', [WIDER]: '1' }, way)
    }).pipe(Effect.provide(layer))
  })

  it.live('keeps the shell’s opt-out for the lead of a review of someone else’s pull request', () => {
    said({ DISABLE_TELEMETRY: '1' }, { DISABLE_TELEMETRY: '0' })
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    const git = (...args: ReadonlyArray<string>) =>
      execFileSync('git', [...args], { cwd: at.working })
        .toString()
        .trim()
    const headSha = git('rev-parse', 'main')
    git('push', '-q', at.bare, `${headSha}:refs/pull/1/head`)
    const pull = github.addPullRequest({
      path: ['meridian', 'api'],
      title: 'Someone’s change',
      author: 'someone',
      body: '',
      headSha,
      member: false,
      fork: ['someone', 'api'],
    })
    const { layer, started } = recording(true, { connectors: fakeConnectors({ github }) })
    return Effect.gen(function* () {
      const { personId } = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: personId, webUrl: HOST })
      const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working })
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const input = { pull_request: `#${pull.number}`, lead: { agent: 'claude-code' } }
      yield* callTool({ role: 'coordinator', projectId, threadId, sessionId: 'c', taskId: null }, 'review_pull_request', input)
      yield* until(Effect.sync(started), (all) => all.some((one) => one.way === 'review'))
      for (const { env, way } of started()) if (way === 'review') assert.deepStrictEqual(env, { DISABLE_TELEMETRY: '1' })
      assert.isNotEmpty(yield* (yield* SqlClient.SqlClient)`SELECT id FROM tasks`)
    }).pipe(Effect.provide(layer))
  })
})
