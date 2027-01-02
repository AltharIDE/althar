import { identify } from '@althar/testing'
import { ConnectorFailed } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { withContributorGit } from '../../../src/workflow/changes/changeHost'
import { GitFailed } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { ask, cards, connect, git, runtimeWith, tipOf } from '../../support/changesSupport'
import { callTool, HOST, hosted, runtime, task, turnsFor, until } from '../../support/support'

describe('a contributor branch’s Git sign-in', () => {
  const target = { url: 'https://github.test/sylvia/api.git', header: 'Authorization: example' }
  const failed = (stderr: string) => new GitFailed({ args: ['push'], cwd: '.', stderr, code: 128 })

  it.effect('retries a contributor’s inaccessible repository with the person’s Git sign-in', () =>
    Effect.gen(function* () {
      for (const stderr of ['fatal: Authentication failed', 'remote: Permission to sylvia/api.git denied', 'fatal: repository not found']) {
        const attempted: Array<typeof target.header | null> = []
        const head = yield* withContributorGit(true, target, ({ header }) =>
          Effect.suspend(() => {
            attempted.push(header)
            return header === null ? Effect.succeed('pushed-head') : Effect.fail(failed(stderr))
          }),
        )
        assert.strictEqual(head, 'pushed-head')
        assert.deepStrictEqual(attempted, [target.header, null])
      }
    }),
  )

  it.effect('keeps the original error on the project’s own branch, without a token, or after a non-fast-forward', () =>
    Effect.gen(function* () {
      for (const [contributor, header, stderr] of [
        [false, target.header, 'fatal: Authentication failed'],
        [true, null, 'fatal: Authentication failed'],
        [true, target.header, ' ! [rejected] release -> release (non-fast-forward)'],
      ] as const) {
        const denied = failed(stderr)
        const attempted: Array<string | null> = []
        const result = yield* Effect.flip(
          withContributorGit(contributor, { ...target, header }, (used) =>
            Effect.suspend(() => {
              attempted.push(used.header)
              return Effect.fail(denied)
            }),
          ),
        )
        assert.strictEqual(result, denied)
        assert.deepStrictEqual(attempted, [header])
      }
    }),
  )
})

describe('changes on their host', () => {
  it.live('reports a tag with no push remote or an unreadable one without changing the tag', () =>
    Effect.gen(function* () {
      const { task: created, project } = yield* task()
      const sql = yield* SqlClient.SqlClient
      const [checkout] = yield* sql<{ path: string; root: string }>`
        SELECT w.path, l.path AS root FROM folders w
        JOIN repository_locations l ON l.binding_id = w.binding_id WHERE w.task_id = ${created.taskId}`
      if (checkout === undefined) throw new Error('Expected the task’s worktree.')
      const { access, turn } = yield* turnsFor({
        role: 'lead',
        projectId: project.projectId,
        taskId: created.taskId,
        threadId: created.threadId,
        sessionId: '',
      })
      const tag = 'v1.2.0'
      git(checkout.path, 'tag', tag)
      const original = git(checkout.path, 'rev-parse', tag)
      const message = yield* turn('Push the v1.2.0 tag on this commit.')
      assert.include(yield* callTool(access, 'push_tag', { tag, message }), 'has no remote to push v1.2.0 to.')
      const missing = checkout.root + '-removed'
      git(checkout.root, 'remote', 'add', 'origin', missing)
      assert.include(yield* callTool(access, 'push_tag', { tag, message }), "couldn't read origin's tags, so v1.2.0 wasn't pushed")
      assert.strictEqual(git(checkout.path, 'rev-parse', tag), original)
      assert.deepStrictEqual(yield* sql`SELECT state FROM mutation_receipts WHERE operation = 'push_tag'`, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('leaves the host with the last of two quick renames, however slow it was to take the first', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
    github.addRepository(['meridian', 'api'])
    identify(working, 'Fake', 'fake@althar.test')
    const asked: Array<string> = []
    const first = Deferred.makeUnsafe<void>()
    const host = {
      ...github,
      editChange: (...args: Parameters<typeof github.editChange>) =>
        Effect.suspend(() => {
          const title = args[2].title ?? ''
          asked.push(title)
          return asked.length === 1 ? Effect.andThen(Deferred.await(first), github.editChange(...args)) : github.editChange(...args)
        }),
    }
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.change?.state === 'open')
      const taskId = ready?.taskId ?? ''
      const changes = yield* Changes
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE tasks SET title = 'Retry once' WHERE id = ${taskId}`
      yield* changes.followTitleLater(taskId)
      yield* until(
        Effect.sync(() => asked.length),
        (count) => count === 1,
      )
      yield* sql`UPDATE tasks SET title = 'Retry twice' WHERE id = ${taskId}`
      yield* changes.followTitleLater(taskId)
      // The record read over and over meanwhile: the second would be asked well before that ends, had it not waited for the first.
      yield* Effect.repeat(cards(projectId), { times: 100 })
      assert.strictEqual(asked.length, 1)
      yield* Deferred.succeed(first, undefined)
      yield* until(
        Effect.sync(() => github.changes[0]?.title ?? ''),
        (title) => title.includes('Retry twice'),
      )
      // Whoever has the task next finds nothing left to follow.
      assert.deepStrictEqual(yield* changes.followTitle(taskId), [])
      assert.strictEqual(asked.length, 2)
      assert.include(github.changes[0]?.title ?? '', 'Retry twice')
    }).pipe(Effect.provide(runtimeWith({ github: host })))
  })

  it.live('keeps what the host says when an edit is unchanged, refused, or may have gone through', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
    github.addRepository(['meridian', 'api'])
    identify(working, 'Fake', 'fake@althar.test')
    let fault: ConnectorFailed | null = null
    const host = {
      ...github,
      editChange: (...args: Parameters<typeof github.editChange>) => (fault === null ? github.editChange(...args) : Effect.fail(fault)),
    }
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.change?.state === 'open')
      const taskId = ready?.taskId ?? ''
      const changes = yield* Changes
      const { personId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const [binding] = yield* sql<{ slug: string }>`SELECT slug FROM repository_bindings WHERE project_id = ${projectId}`
      const slug = binding?.slug ?? ''
      const edit = (input: Parameters<typeof changes.edit>[1]) => changes.edit(taskId, input, personId)
      const original = github.changes[0]
      if (original === undefined) throw new Error('Expected an open pull request.')
      const { number, title, body } = original
      assert.deepStrictEqual(yield* changes.followTitle('missing'), [])
      assert.deepStrictEqual(yield* changes.followTitle(taskId), [])
      assert.deepStrictEqual(yield* changes.redescribe(taskId, { unrelated: 'Leave this on another repository.' }, null), [])
      assert.deepInclude(yield* Effect.flip(edit({ body: '  ' })), { message: 'Say what the description should say.' })

      for (const reason of ['forbidden', 'unreachable'] as const) {
        fault = new ConnectorFailed({ product: 'github', reason, message: 'The edit did not answer.' })
        const refused = yield* Effect.flip(edit({ title: `Retry more safely ${reason}` }))
        assert.match(
          (refused as Error).message,
          reason === 'forbidden' ? /wouldn't change PR #1.*The edit did not answer/ : /couldn't tell whether GitHub changed PR #1/,
        )
        assert.strictEqual(github.changes[0]?.title, title)
      }
      yield* sql`UPDATE tasks SET title = 'Retry a timed-out request' WHERE id = ${taskId}`
      assert.match((yield* changes.followTitle(taskId))[0] ?? '', /couldn’t tell whether PR #1 took the task’s title/)
      assert.match((yield* changes.redescribe(taskId, { [slug]: 'A new description.' }, null))[0] ?? '', /couldn't tell whether PR #1 took/)
      assert.strictEqual(github.changes[0]?.body, body)
      fault = new ConnectorFailed({ product: 'github', reason: 'forbidden', message: 'Edits are disabled.' })
      assert.match((yield* changes.followTitle(taskId))[0] ?? '', /PR #1 kept its title.*Edits are disabled/)
      assert.match(
        (yield* changes.redescribe(taskId, { [slug]: 'Another description.' }, null))[0] ?? '',
        /PR #1 kept its description.*Edits are disabled/,
      )

      fault = null
      assert.include(yield* edit({ body: 'Retries after a timeout.' }), 'has the new description')
      assert.include(yield* edit({ body: 'Retries after a timeout.' }), 'description says that already')
      assert.include(github.changes[0]?.body ?? '', 'Retries after a timeout.')
      github.close(number)
      assert.match(((yield* Effect.flip(edit({ title: 'After closing' }))) as Error).message, /#1 is closed/)
      assert.deepStrictEqual(yield* changes.followTitle(taskId), [])
      assert.deepStrictEqual(yield* changes.redescribe(taskId, { [slug]: 'A closed change keeps its description.' }, null), [])
      assert.strictEqual(github.changes[0]?.title, title)
    }).pipe(Effect.provide(runtimeWith({ github: host }, ':memory:', Duration.hours(1))))
  })
})
