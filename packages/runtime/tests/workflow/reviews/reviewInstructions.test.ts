import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { played, script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { repository, runtime, until } from '../../support/support'

/*
 * A change's reviewer is given the repository's own instructions for its reviewers (DEV-319), from its default branch:
 * never as the change under review has them, which may rewrite them. Its report keeps which files it was given, and
 * the task's thread reads them with it.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })
    .toString()
    .trim()

describe('a change’s reviewer', () => {
  it.live('is given the repository’s REVIEW.md from main, not as the change rewrote it, and its report names it', () => {
    // Its lead adds a line to REVIEW.md, as a change that loosens the rules would; its reviewer passes it.
    const agent = script({
      lead: [
        [
          { commit: 'REVIEW.md', message: 'Ask for less' },
          { call: 'finish_step', input: { summary: 'Asked for less.', built: 'The rules ask for less.' } },
        ],
      ],
      reviewer: [[{ call: 'report_review', input: { verdict: 'pass', summary: 'It holds.' } }]],
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projects = yield* Projects
      const plans = yield* Plans
      const instance = yield* Instance
      const path = repository()
      writeFileSync(join(path, 'REVIEW.md'), 'Every migration needs a down step.\n')
      git(path, 'add', 'REVIEW.md')
      git(path, 'commit', '-q', '-m', 'Review rules')
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: opened.projectId,
        title: 'Loosen the review rules',
        description: 'Ask for less.',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: opened.projectId as ProjectId,
        taskId: created.taskId,
        steps: [
          { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
          { key: 'review', agentId: 'codex', model: null, skipped: false },
        ],
        reason: null,
        actorId: instance.personId,
        end: null,
      })
      yield* plans.start(planId, instance.personId)
      const reports = Effect.map(Effect.orDie((yield* Queries).thread(created.threadId)), (snapshot) =>
        snapshot.items.flatMap((item) => (item.kind === 'step_result' && item.content.step === 'review' ? [item.content] : [])),
      )
      const [report] = yield* until(reports, (all) => all.length > 0)
      played(agent)

      // Its brief gave main's rules, quoted as the repository's, just before what to look for; not the line the lead added.
      const brief = agent.given.find((one) => one.role === 'reviewer')?.prompt ?? assert.fail('no reviewer brief')
      assert.include(brief, "The repository's own instructions for its reviewers, as the team wrote them on the default branch")
      assert.include(brief, 'REVIEW.md on main:\n> Every migration needs a down step.\n\nLook for what would make the change wrong')
      assert.notInclude(brief, '> REVIEW.md')

      // Its report names what it was given, as the task's thread reads it.
      const [binding] = yield* sql<{ name: string }>`SELECT display_name AS name FROM repository_bindings`
      assert.deepStrictEqual(report?.instructions, [{ repository: binding?.name ?? '', path: 'REVIEW.md', branch: 'main', cut: false }])
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { script: agent })))))
  })
})
