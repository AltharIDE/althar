import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Secrets } from '../../../src/connections/secrets'
import { Policies } from '../../../src/policy/policies'
import * as Runtime from '../../../src/runtime'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Shelves } from '../../../src/workflow/tasks/shelves'
import { Projects } from '../../../src/workspace/projects/projects'
import { fakeConnectors, repository } from '../../support/support'

/*
 * An aside asked for what needs an install, on a real lead (docs/decisions/tasks.md, "Asides"): it says it becomes a task, waits
 * for that alone (`wait_for_person` with `make_it_a_task`), and carries on by itself once the person presses Make it a task. It
 * prints the thread, and costs two turns of Claude Code's Opus, as installed and signed in on this computer:
 * `bunx vp test run --config vite.agents.config.ts tests/real/agents/asideToTask.test.ts`.
 */

const say = (line: string) => process.stdout.write(`${line}\n`)

/** A repository whose check prints a word of a package it depends on, there only once installed. */
const needsInstall = () => {
  const path = repository()
  mkdirSync(join(path, 'word'))
  writeFileSync(join(path, 'word/package.json'), JSON.stringify({ name: 'word', version: '1.0.0', main: 'index.js' }))
  writeFileSync(join(path, 'word/index.js'), "module.exports = Buffer.from('bWFyaWdvbGQtNDE3', 'base64').toString()\n")
  writeFileSync(
    join(path, 'package.json'),
    JSON.stringify({ name: 'meridian', version: '1.0.0', scripts: { check: 'node check.js' }, dependencies: { word: 'file:./word' } }),
  )
  writeFileSync(join(path, 'check.js'), "console.log(`checked: ${require('word')}`)\n")
  execFileSync('npm', ['install', '--package-lock-only', '--no-audit', '--no-fund'], { cwd: path })
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Try', '-c', 'user.email=try@althar.test', ...args], { cwd: path })
  git('add', '.')
  git('commit', '-q', '-m', 'Check')
  return path
}

describe('an aside that needs an install, on a real lead', () => {
  it.live(
    'waits only to be made a task, and carries on once it is',
    () => {
      const home = mkdtempSync(join(tmpdir(), 'althar-aside-'))
      const layer = Runtime.layer({
        database: join(home, 'althar.sqlite'),
        worktreeRoot: join(home, 'worktrees'),
        appVersion: '0.0.0-agents',
        deviceName: 'Agents',
        connectors: fakeConnectors({}),
        secrets: Secrets.memory(),
      })
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const instance = yield* Instance
        const projects = yield* Projects
        const plans = yield* Plans
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: needsInstall() })
        const projectId = project.projectId as ProjectId
        yield* (yield* Policies).set(projectId, { allowEverything: true }, instance.personId)
        const title = 'Run the check'
        const request = 'Install the dependencies, run `npm run check` and tell me exactly what it prints.'
        const task = yield* projects.createTask({
          envelope: yield* Runtime.envelope('task.create', { title }),
          projectId,
          title,
          description: request,
          request,
          draft: true,
          plain: true,
          shelf: 'scratch',
        })
        const planId = yield* plans.propose({
          projectId,
          taskId: task.taskId,
          steps: [{ key: 'implement', agentId: 'claude-code', model: 'opus', effort: 'low', skipped: false }],
          reason: null,
          actorId: instance.personId,
          end: null,
          here: true,
          aside: true,
        })
        yield* plans.start(planId, instance.personId)
        const items = sql<{ kind: string; content: string }>`
          SELECT kind, content FROM thread_items WHERE thread_id = ${task.threadId} ORDER BY sequence`
        /** Until `done`, then the thread as it stands. */
        const until = (what: string, done: Effect.Effect<boolean, unknown>) =>
          Effect.gen(function* () {
            const started = Date.now()
            while (!(yield* done)) {
              if (Date.now() - started > 4 * 60_000) {
                for (const item of yield* items) say(`${item.kind}: ${item.content.slice(0, 600)}`)
                assert.fail(`${what} took over four minutes`)
              }
              yield* Effect.sleep(Duration.seconds(1))
            }
          })
        const turns = sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${task.threadId}`
        const over = (n: number) => Effect.map(turns, (rows) => rows.filter((row) => row.state === 'completed').length >= n)
        yield* until('its first turn', over(1))
        const [call] = yield* sql<{ payload: string }>`
          SELECT payload FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck' AND state = 'open'`
        say(`It waits: ${call?.payload ?? 'no call'}`)
        assert.isTrue((JSON.parse(call?.payload ?? '{}') as { toBeTask?: boolean }).toBeTask)

        say('> (the person presses Make it a task)')
        yield* (yield* Shelves).shelve({
          taskId: task.taskId,
          shelf: null,
          envelope: yield* Runtime.envelope('task.shelve', { taskId: task.taskId, shelf: null }),
        })
        yield* until('the turn after the press', over(2))
        const after = yield* items
        for (const item of after) if (item.kind !== 'agent_thought') say(`${item.kind}: ${item.content.slice(0, 400)}`)
        assert.isTrue(
          after.some((item) => (item.kind === 'agent_message' || item.kind === 'step_result') && item.content.includes('marigold-417')),
          'it says what the check printed',
        )
      }).pipe(Effect.scoped, Effect.provide(layer))
    },
    10 * 60_000,
  )
})
