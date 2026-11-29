import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { errandTaskPull } from '../src/errandTask'
import { github, PATH, link, project, turn, withHost } from './errandSupport'
import { callTool, HOST } from './support'

/*
 * The pull request a release errand's step means by a task's name: the one
 * a merge step of the errand bound, else the one the task follows, else the
 * one it merged; never a guess among several. Every host here is a fake.
 */

const refusal = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
  Effect.map(Effect.flip(effect), (error) => (error instanceof Error ? error.message : String(error)))

describe('a task’s pull request, for an errand’s step', () => {
  it.live('is none before it opens, the one it follows, refused among several, and refused for a task the project hasn’t', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { sql, projectId, taskId, slug } = yield* project(working)
      assert.strictEqual(
        yield* refusal(errandTaskPull(projectId, 'no-such-task')),
        'This project has no task no-such-task. list_tasks shows them.',
      )
      // Not open yet: nothing to read, and nothing refused.
      assert.isNull(yield* errandTaskPull(projectId, slug))
      const first = host.addPullRequest({ path: PATH, title: 'Release 0.9.0', author: 'you' })
      yield* link(sql, { projectId, taskId }, first, { listening: true })
      // By its slug or its id, as the host has it now.
      for (const reference of [slug, taskId]) {
        const pull = yield* errandTaskPull(projectId, reference)
        assert.strictEqual(pull?.number, first.number)
        assert.strictEqual(pull?.change.state, 'open')
        assert.deepStrictEqual(pull?.repository.path, PATH)
      }
      const second = host.addPullRequest({ path: PATH, title: 'Release 0.9.0, again', author: 'you' })
      yield* link(sql, { projectId, taskId }, second, { listening: true })
      assert.strictEqual(
        yield* refusal(errandTaskPull(projectId, slug)),
        `${slug} has several pull requests. Keep a step for each PR by its link.`,
      )
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('once merged and no longer followed, is still the one that landed, for a step after its merge', () => {
    const { host, repository, working } = github()
    return Effect.gen(function* () {
      const { sql, projectId, taskId, slug } = yield* project(working)
      const pull = host.addPullRequest({ path: PATH, title: 'Release 0.9.0', author: 'you' })
      yield* host.merge(repository, pull)
      yield* link(sql, { projectId, taskId }, pull, { listening: false, state: 'merged' })
      const found = yield* errandTaskPull(projectId, slug)
      assert.strictEqual(found?.number, pull.number)
      assert.strictEqual(found?.change.state, 'merged')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('keeps the one its errand’s merge step bound, though the task follows another since', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { sql, projectId, coordinator, taskId, slug } = yield* project(working)
      const message = yield* turn(coordinator, 'merge the release PR once it’s open')
      const errand = yield* callTool(coordinator, 'keep_errand', {
        message,
        steps: [
          {
            key: 'merge-release',
            tool: 'merge_pull_request',
            taskId: slug,
            target: `task:${slug}`,
            request: {},
            waits: [{ kind: 'task_pull_request', target: slug }],
          },
        ],
      })
      assert.match(errand, /^errand_/)
      const first = host.addPullRequest({ path: PATH, title: 'Release 0.9.0', author: 'you' })
      const bound = yield* link(sql, { projectId, taskId }, first, { listening: true })
      // The merge step binds the pull request it merges, as merge_pull_request does.
      yield* sql`UPDATE errand_steps SET target = ${bound} WHERE errand_id = ${errand} AND step_key = 'merge-release'`
      const later = host.addPullRequest({ path: PATH, title: 'Another change', author: 'you' })
      yield* link(sql, { projectId, taskId }, later, { listening: true })
      assert.strictEqual((yield* errandTaskPull(projectId, slug, errand))?.number, first.number)
      // Without the errand, the task follows two and none is guessed.
      assert.include(yield* refusal(errandTaskPull(projectId, slug)), 'has several pull requests')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('says what it couldn’t read: a host that can’t see it, or a store that failed', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { sql, projectId, taskId, slug } = yield* project(working)
      // A pull request the host no longer has: the host's words.
      yield* link(sql, { projectId, taskId }, { id: 'gone', number: 999, url: `${HOST}/${PATH.join('/')}/pull/999` }, { listening: true })
      assert.strictEqual(yield* refusal(errandTaskPull(projectId, slug)), 'That is not there, or Althar’s sign-in can’t see it.')
      // The store can't be read: not a refusal of the task's, said as what failed.
      yield* sql`DROP TABLE errand_steps`
      assert.match(
        yield* refusal(errandTaskPull(projectId, slug, 'errand_00000000000000000000000000000000')),
        /^Could not read the task’s pull request: /,
      )
    }).pipe(Effect.provide(withHost(host)))
  })
})
