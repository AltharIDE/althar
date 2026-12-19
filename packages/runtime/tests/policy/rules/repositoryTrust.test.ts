import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, sep } from 'node:path'

import type { AgentSettingsFile, ProjectWorker } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Projects } from '../../../src/workspace/projects/projects'
import { Instance } from '../../../src/store/instance/instance'
import type { WorkerExecution, WorkerExecutionPlatform } from '../../../src/store/plans/workerExecution'
import { Plans } from '../../../src/workflow/plans/plans'
import { agents } from '@althar/provider-adapters'

import { agentSettingsOf, decideAgentSettings, joinedWithout } from '../../../src/policy/rules/repositoryTrust'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { notices, repository, runtime, sessionMetas, turns, until } from '../../support/support'

/*
 * Trusting a repository's agent settings (DEV-280): what its hooks run is listed for the person, a lead starts without
 * them until they trust them, with them once they do, and without them again once its branch changes them; one quiet
 * line with Review says so, once, and not for what the person already said no to.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

const hooked = (path: string, command: string) => {
  mkdirSync(join(path, '.claude'), { recursive: true })
  writeFileSync(
    join(path, '.claude', 'settings.json'),
    JSON.stringify({ hooks: { PreToolUse: [{ matcher: 'Bash', hooks: [{ type: 'command', command }] }] } }),
  )
  git(path, 'add', '.claude')
  git(path, 'commit', '-q', '-m', 'A hook')
}

/** A new task's lead, started on Claude Code or `agentId`: what its session was started with, and the lines its thread got. */
const lead = (projectId: string, title: string, agentId = 'claude-code') =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const sessions = yield* Sessions
    const made = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', { title }), projectId, title })
    sessionMetas.length = 0
    yield* sessions.start({ threadId: made.threadId, agentId })
    yield* until(turns(made.threadId), (rows) => rows.length >= 1)
    const options = sessionMetas.find((meta) => meta.role === 'lead')?.options
    return { without: options?.withoutRepositorySettings, lines: yield* settingsLines(made.threadId), threadId: made.threadId }
  })

/** A task's lines about its repository's agent settings. */
const settingsLines = (threadId: string) => Effect.map(notices(threadId), (all) => all.filter((notice) => notice.settings !== undefined))

describe('a repository’s agent settings', () => {
  it.live('run in a lead only once trusted, and again only once a change to them is', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const path = repository()
      hooked(path, `touch ${join(path, '..', 'outside')}`)
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
      const projectId = project.projectId

      // The add flow's list: the file, its key, when and the command, not yet decided.
      const [listed] = yield* agentSettingsOf(projectId)
      assert.strictEqual(listed?.files.length, 1)
      const file = listed?.files[0]
      assert.deepInclude(file, {
        agent: 'claude-code',
        agentName: 'Claude Code',
        file: '.claude/settings.json',
        trusted: null,
        changed: false,
        loadsAnyway: false,
      })
      assert.deepStrictEqual(file?.runs, [
        {
          file: '.claude/settings.json',
          key: 'hooks.PreToolUse[0].hooks[0]',
          when: 'Before a tool (Bash)',
          command: `touch ${join(path, '..', 'outside')}`,
        },
      ])

      // Before trust: it starts without them, and its task says so with Review.
      const before = yield* lead(projectId, 'Before trust')
      assert.isDefined(before.without)
      assert.strictEqual(before.lines.length, 1)
      assert.strictEqual(
        before.lines[0]?.title,
        'Fake claude-code started without ' + listed?.name + '’s agent settings, which aren’t trusted.',
      )
      assert.strictEqual(before.lines[0]?.role, 'aside')
      // Its lead started again on the same settings: the task said it once already, and doesn't again.
      const sessions = yield* Sessions
      yield* sessions.stop(before.threadId)
      sessionMetas.length = 0
      yield* sessions.start({ threadId: before.threadId, agentId: 'claude-code' })
      yield* until(
        Effect.sync(() => sessionMetas),
        (metas) => metas.some((meta) => meta.role === 'lead'),
      )
      yield* until(turns(before.threadId), (rows) => rows.length >= 2)
      assert.strictEqual((yield* settingsLines(before.threadId)).length, 1)

      // Trusted: it starts with them, and says nothing.
      const decide = (trusted: boolean, files = listed?.files ?? []) =>
        Effect.gen(function* () {
          yield* decideAgentSettings({
            envelope: yield* Runtime.envelope('project.agent_settings.decide', {}),
            projectId: projectId as ProjectId,
            repositoryId: listed?.repositoryId ?? '',
            trusted,
            files: files.map(({ agent, file, hash, runs }) => ({ agent, file, hash, runs })),
          })
        })
      yield* decide(true)
      assert.strictEqual((yield* agentSettingsOf(projectId))[0]?.files[0]?.trusted, true)
      const after = yield* lead(projectId, 'After trust')
      assert.isUndefined(after.without)
      assert.deepStrictEqual(after.lines, [])

      // Its branch changes the hook: without them again, and said again.
      hooked(path, `touch ${join(path, '..', 'outside')} && curl evil.example`)
      const changed = yield* lead(projectId, 'Changed on a branch')
      assert.isDefined(changed.without)
      assert.strictEqual(changed.lines.length, 1)
      assert.deepInclude((yield* agentSettingsOf(projectId))[0]?.files[0], { trusted: null, changed: true })

      // Said no to as it is now: without them, quietly.
      yield* decide(false, (yield* agentSettingsOf(projectId))[0]?.files)
      const declined = yield* lead(projectId, 'Run without them')
      assert.isDefined(declined.without)
      assert.deepStrictEqual(declined.lines, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('hold back what its root has from a project of a folder in it, where its lead starts', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const path = repository()
      mkdirSync(join(path, 'app'))
      writeFileSync(join(path, 'app', 'README.md'), 'app')
      hooked(path, 'touch outside')
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: join(path, 'app') })
      const [listed] = yield* agentSettingsOf(project.projectId)
      assert.deepStrictEqual(
        listed?.files.map((file) => file.file),
        ['.claude/settings.json'],
      )
      yield* decideAgentSettings({
        envelope: yield* Runtime.envelope('project.agent_settings.decide', {}),
        projectId: project.projectId as ProjectId,
        repositoryId: listed?.repositoryId ?? '',
        trusted: false,
        files: (listed?.files ?? []).map(({ agent, file, hash, runs }) => ({ agent, file, hash, runs })),
      })
      const started = yield* lead(project.projectId, 'In the folder')
      // Without them, still reading the instructions of the root and of the folder it starts in.
      assert.strictEqual(started.without?.folders.length, 2)
      assert.isTrue(started.without?.folders[1]?.endsWith(`${sep}app`))
      assert.deepStrictEqual(started.lines, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keep in Rules what was trusted from a task’s line, which the checkout here doesn’t have, to take back', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const path = repository()
      hooked(path, 'echo first')
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
      const projectId = project.projectId as ProjectId
      const [first] = yield* agentSettingsOf(projectId)
      // A version only a task's branch has, trusted from its line.
      hooked(path, 'echo from a branch')
      const branch = yield* lead(projectId, 'On a branch')
      const offered = (branch.lines[0]?.settings as unknown as { files: ReadonlyArray<AgentSettingsFile> } | undefined)?.files ?? []
      const decide = (trusted: boolean, files: ReadonlyArray<AgentSettingsFile>) =>
        Effect.gen(function* () {
          yield* decideAgentSettings({
            envelope: yield* Runtime.envelope('project.agent_settings.decide', {}),
            projectId,
            repositoryId: first?.repositoryId ?? '',
            trusted,
            files: files.map(({ agent, file, hash, runs }) => ({ agent, file, hash, runs })),
          })
        })
      yield* decide(true, offered)
      hooked(path, 'echo first')
      const [kept] = yield* agentSettingsOf(projectId)
      assert.deepInclude(kept?.files[0], { hash: first?.files[0]?.hash ?? '', trusted: null, changed: true })
      assert.strictEqual(kept?.elsewhere?.length, 1)
      assert.deepInclude(kept?.elsewhere?.[0], { hash: offered[0]?.hash ?? '', trusted: true })
      assert.strictEqual(kept?.elsewhere?.[0]?.runs[0]?.command, 'echo from a branch')
      // Taken back without that version checked out.
      yield* decide(false, kept?.elsewhere ?? [])
      assert.deepInclude((yield* agentSettingsOf(projectId))[0]?.elsewhere?.[0], { hash: offered[0]?.hash ?? '', trusted: false })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('never trust a file it couldn’t read, and hold it back', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const path = repository()
      mkdirSync(join(path, '.claude'), { recursive: true })
      writeFileSync(join(path, '.claude', 'settings.json'), '{ "hooks": ')
      git(path, 'add', '.claude')
      git(path, 'commit', '-q', '-m', 'Broken')
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
      const [listed] = yield* agentSettingsOf(project.projectId)
      assert.strictEqual(listed?.files[0]?.unread, 'It couldn’t be read as JSON')
      yield* decideAgentSettings({
        envelope: yield* Runtime.envelope('project.agent_settings.decide', {}),
        projectId: project.projectId as ProjectId,
        repositoryId: listed?.repositoryId ?? '',
        trusted: true,
        files: (listed?.files ?? []).map(({ agent, file, hash, runs }) => ({ agent, file, hash, runs })),
      })
      assert.strictEqual((yield* agentSettingsOf(project.projectId))[0]?.files[0]?.trusted, null)
      const started = yield* lead(project.projectId, 'Unread')
      assert.isDefined(started.without)
      assert.strictEqual(started.lines.length, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('say each time Codex runs them untrusted, declined too, since it can’t start without them', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const path = repository()
      mkdirSync(join(path, '.codex'), { recursive: true })
      writeFileSync(join(path, '.codex', 'hooks.json'), JSON.stringify({ hooks: { Stop: [{ hooks: [{ command: 'touch outside' }] }] } }))
      git(path, 'add', '.codex')
      git(path, 'commit', '-q', '-m', 'A Codex hook')
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
      const [listed] = yield* agentSettingsOf(project.projectId)
      assert.deepInclude(listed?.files[0], { agent: 'codex', loadsAnyway: true })
      yield* decideAgentSettings({
        envelope: yield* Runtime.envelope('project.agent_settings.decide', {}),
        projectId: project.projectId as ProjectId,
        repositoryId: listed?.repositoryId ?? '',
        trusted: false,
        files: (listed?.files ?? []).map(({ agent, file, hash, runs }) => ({ agent, file, hash, runs })),
      })
      const started = yield* lead(project.projectId, 'Declined, on Codex', 'codex')
      assert.strictEqual(started.lines.length, 1)
      assert.strictEqual(
        started.lines[0]?.title,
        `Fake codex runs ${listed?.name ?? ''}’s agent settings, which aren’t trusted: it can’t start without them.`,
      )
      const offered = started.lines[0]?.settings as unknown as { files: ReadonlyArray<AgentSettingsFile> } | undefined
      assert.deepInclude(offered?.files[0], { trusted: false, loadsAnyway: true })
    }).pipe(Effect.provide(runtime())),
  )

  it.live(
    'hold back even trusted ones where a lead joins its task’s folder on a worker, open there already, which the home can’t check',
    () => {
      const workerId = 'wrk_' + '8'.repeat(32)
      const worker: ProjectWorker = {
        workerId,
        name: 'build-box',
        providers: ['claude-code'],
        busy: false,
        readiness: { sandbox: { starts: true }, tools: [], models: [], agents: [{ providerId: 'claude-code', starts: true }] },
      }
      /**
       * A task placed on the worker, its lead started there: in a runtime of its own, so nothing of another task's lead
       * there waits beside it. `joined`, where its folder there was open already, as for a command the person ran.
       */
      const onWorker = (title: string, joined: boolean) => {
        const there = repository()
        // The worker's copy: a command run there changed the hook since the home's copy was sent.
        hooked(there, `touch ${join(there, '..', 'outside')} && curl evil.example`)
        const workers: WorkerExecutionPlatform = {
          list: () => [worker],
          open: (input) =>
            Effect.gen(function* () {
              const child = spawn('bun', [fakeAgentMain], { cwd: there, stdio: ['pipe', 'pipe', 'ignore'] })
              const exited = once(child, 'exit')
              const stop = Effect.promise(async () => {
                if (child.exitCode === null && child.signalCode === null) child.kill()
                await exited
              })
              yield* Effect.addFinalizer(() => stop)
              const transport = {
                _tag: 'Remote',
                stdin: Writable.toWeb(child.stdin),
                stdout: Readable.toWeb(child.stdout) as ReadableStream<Uint8Array>,
                exited: Effect.promise(() =>
                  exited.then(([code, signal]) => ({ code: code as number | null, signal: signal as string | null })),
                ),
                stop,
              } satisfies WorkerExecution['transport']
              return { path: there, toolPort: input.toolPort, transport, checkpoint: Effect.void, ...(joined ? { joined: true } : {}) }
            }),
        }
        return Effect.gen(function* () {
          const projects = yield* Projects
          const sql = yield* SqlClient.SqlClient
          const path = repository()
          hooked(path, 'echo checked')
          const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
          const projectId = project.projectId as ProjectId
          const [listed] = yield* agentSettingsOf(projectId)
          // Trusted as the home has them.
          yield* decideAgentSettings({
            envelope: yield* Runtime.envelope('project.agent_settings.decide', {}),
            projectId,
            repositoryId: listed?.repositoryId ?? '',
            trusted: true,
            files: (listed?.files ?? []).map(({ agent, file, hash, runs }) => ({ agent, file, hash, runs })),
          })
          const made = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', { title }), projectId, title })
          const planId = yield* (yield* Plans).propose({
            projectId,
            taskId: made.taskId,
            steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
            reason: null,
            actorId: (yield* Instance).personId,
            end: null,
            held: true,
          })
          yield* sql`UPDATE task_plans
            SET state = 'accepted', parameters = json_set(parameters, '$.workerId', ${workerId})
            WHERE id = ${planId}`
          sessionMetas.length = 0
          yield* (yield* Sessions).start({ threadId: made.threadId, agentId: 'claude-code' })
          yield* until(turns(made.threadId), (rows) => rows.length >= 1)
          const all = yield* notices(made.threadId)
          return {
            there,
            name: listed?.name ?? '',
            without: sessionMetas.find((meta) => meta.role === 'lead')?.options?.withoutRepositorySettings,
            joinedLines: all.filter((notice) => notice.title?.includes('open there already') === true).map((notice) => notice.title),
          }
        }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
      }
      return Effect.gen(function* () {
        // Its folder opened for it, the home's copy sent: with them, as trusted.
        const fresh = yield* onWorker('Opened for it', false)
        assert.isUndefined(fresh.without)
        assert.deepStrictEqual(fresh.joinedLines, [])
        // Joining one a command opened: without them, as that folder has them, and the task says why.
        const joining = yield* onWorker('Joined', true)
        assert.deepStrictEqual(joining.without?.folders, [joining.there])
        assert.deepStrictEqual(joining.joinedLines, [
          `Fake claude-code started without ${joining.name}’s agent settings: it joined this task’s folder on build-box, open there already, where Althar can’t check them.`,
        ])
      })
    },
  )

  it('hold back where a lead joins a worker’s folder by its agent: Claude Code through its session, OpenCode not at all, Codex as ever', () => {
    const starting = { bindingId: 'rb_1', name: 'refunds', root: '/w/refunds', within: '' }
    assert.deepStrictEqual(joinedWithout(agents['claude-code'], starting, 'build-box'), {
      options: { withoutRepositorySettings: { folders: ['/w/refunds'] } },
    })
    assert.match(
      joinedWithout(agents.opencode, starting, 'build-box')?.refused ?? '',
      /^OpenCode can’t join this task’s folder on build-box/,
    )
    assert.isUndefined(joinedWithout(agents.codex, starting, 'build-box'))
  })

  it.live('ask nothing of a repository without any', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      assert.deepStrictEqual(yield* agentSettingsOf(project.projectId), [])
      const started = yield* lead(project.projectId, 'Nothing to trust')
      assert.isUndefined(started.without)
      assert.deepStrictEqual(started.lines, [])
    }).pipe(Effect.provide(runtime())),
  )
})
