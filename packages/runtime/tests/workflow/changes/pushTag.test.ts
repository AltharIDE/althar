import { removeTreeSync } from '@althar/testing'
import { execFileSync } from 'node:child_process'
import { chmodSync, existsSync, mkdtempSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Ids, newId } from '@althar/domain'
import { Duration, Effect, Fiber } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Permissions } from '../../../src/policy/permissions/permissions'
import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { timestamp } from '../../../src/store/records/records'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { TAG_ANSWERED_WITHIN } from '../../../src/workflow/changes/changeRecords'
import { callTool, notices, onTestClock, repository, runtime, turns, until } from '../../support/support'

/*
 * A tag the lead makes, pushed by Althar (ADR-013): agents have no sign-in
 * to the code host, and a tag often starts a release, so it waits for the
 * person as the lead's own push of it would, and goes up only once allowed.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

/** A task in a repository whose work goes to a bare remote here, with its lead running: the lead's access, its worktree and the remote. */
const leadWithRemote = (origin: 'bare' | 'none' = 'bare') =>
  Effect.gen(function* () {
    const root = repository()
    const remote = mkdtempSync(join(tmpdir(), 'althar-remote-'))
    git(remote, 'init', '-q', '--bare', '-b', 'main')
    if (origin === 'bare') git(root, 'remote', 'add', 'origin', remote)
    const projects = yield* Projects
    const sql = yield* SqlClient.SqlClient
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
    // Asking about more than what can't be undone, as pushing a tag asks there (ADR-097).
    yield* (yield* Policies).set(project.projectId, { allowEverything: false }, (yield* Instance).personId)
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Release 1.0.0',
    })
    const [worktree] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
    const sessions = yield* Sessions
    const sessionId = yield* sessions.start({ threadId: task.threadId, agentId: 'codex' })
    yield* until(turns(task.threadId), (rows) => rows.length >= 1 && rows.every((row) => !['pending', 'delivered'].includes(row.state)))
    const access = { role: 'lead' as const, projectId: project.projectId, threadId: task.threadId, sessionId, taskId: task.taskId }
    return { access, worktree: worktree?.path ?? '', remote, root }
  })

/** The one card waiting on the person: its id and what it shows. */
const card = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [row] = yield* until(
    sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE state = 'open' AND kind = 'permission'`,
    (rows) => rows.length === 1,
  )
  return { id: row?.id ?? '', payload: JSON.parse(row?.payload ?? '{}') as { command?: string; held?: boolean } }
})

const answer = (attentionId: string, decision: 'allow' | 'reject') =>
  Effect.gen(function* () {
    const permissions = yield* Permissions
    yield* permissions.answer({ envelope: yield* Runtime.envelope('attention.answer', { attentionId, decision }), attentionId, decision })
  })

/** Has the repository's pushes to its remote taken by a script of its own, as one whose connection drops part-way. */
const receivesBy = (root: string, script: string) => {
  const path = join(mkdtempSync(join(tmpdir(), 'althar-receive-')), 'receive')
  writeFileSync(path, `#!/bin/sh\n${script}\n`)
  chmodSync(path, 0o755)
  git(root, 'config', 'remote.origin.receivepack', path)
}

describe('push_tag', () => {
  it.live('pushes a tag the lead made once the person allows it, and never one they refused or the remote has', () =>
    Effect.gen(function* () {
      const { access, worktree, remote } = yield* leadWithRemote()

      // Only a tag that is there, by a name git takes.
      assert.include(yield* callTool(access, 'push_tag', { tag: 'v1.0.0' }), "There's no tag v1.0.0 here.")
      assert.include(yield* callTool(access, 'push_tag', { tag: '--mirror' }), "isn't a name git takes for a tag")
      assert.include(yield* callTool(access, 'push_tag', { tag: 'v1.0.0', repository: 'nowhere' }), 'Say which repository')

      writeFileSync(join(worktree, 'CHANGELOG.md'), '1.0.0\n')
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', 'Release 1.0.0')
      const head = git(worktree, 'rev-parse', 'HEAD')
      git(worktree, 'tag', 'v1.0.0')

      // It waits for the person, held for them as a push of tags always is, and goes up once they allow it.
      const pushing = yield* Effect.forkChild(callTool(access, 'push_tag', { tag: 'v1.0.0' }))
      const asked = yield* card
      assert.deepInclude(asked.payload, { command: 'git push origin refs/tags/v1.0.0', held: true })
      assert.strictEqual(git(remote, 'tag', '--list'), '')
      yield* answer(asked.id, 'allow')
      assert.strictEqual(yield* Fiber.join(pushing), `Pushed v1.0.0, on ${head.slice(0, 8)}, to origin.`)
      assert.strictEqual(git(remote, 'rev-parse', 'v1.0.0^{commit}'), head)
      assert.include(
        (yield* notices(access.threadId)).map((notice) => notice.title),
        'Pushed tag v1.0.0 to origin.',
      )

      // Refused, nothing goes up.
      git(worktree, 'tag', 'v1.0.1')
      const refused = yield* Effect.forkChild(callTool(access, 'push_tag', { tag: 'refs/tags/v1.0.1' }))
      yield* answer((yield* card).id, 'reject')
      assert.include(yield* Fiber.join(refused), "v1.0.1 wasn't pushed")
      assert.strictEqual(git(remote, 'tag', '--list'), 'v1.0.0')

      // A tag the remote has on another commit stays as it is there.
      git(worktree, 'tag', '-f', 'v1.0.0', 'HEAD~1')
      const moving = yield* Effect.forkChild(callTool(access, 'push_tag', { tag: 'v1.0.0' }))
      yield* answer((yield* card).id, 'allow')
      assert.include(yield* Fiber.join(moving), 'origin has a tag v1.0.0 already')
      assert.strictEqual(git(remote, 'rev-parse', 'v1.0.0^{commit}'), head)

      // Its lead gone, there is no one to ask for: nothing is asked or pushed.
      git(worktree, 'tag', 'v1.0.2')
      yield* (yield* Sessions).stop(access.threadId)
      assert.include(yield* callTool(access, 'push_tag', { tag: 'v1.0.2' }), 'Only a running lead can push a tag.')
      assert.strictEqual(git(remote, 'tag', '--list'), 'v1.0.0')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('push_tag, where the tag doesn’t go up at once', () => {
  /** A tag on a new commit in the worktree, by its name. */
  const tagged = (worktree: string, tag: string) => {
    writeFileSync(join(worktree, 'CHANGELOG.md'), `${tag}\n`)
    git(worktree, 'add', '.')
    git(worktree, 'commit', '-q', '-m', `Release ${tag}`)
    git(worktree, 'tag', tag)
  }

  /** Pushes the tag as the lead asks, the person allowing it: what the lead is told. */
  const allowed = (access: Parameters<typeof callTool>[0], tag: string) =>
    Effect.gen(function* () {
      const pushing = yield* Effect.forkChild(callTool(access, 'push_tag', { tag }))
      yield* answer((yield* card).id, 'allow')
      return yield* Fiber.join(pushing)
    })

  it.effect('returns while the person hasn’t answered, and tells the lead once they have', () =>
    onTestClock(
      Effect.gen(function* () {
        const { access, worktree, remote } = yield* leadWithRemote()
        tagged(worktree, 'v3.0.0')
        const head = git(worktree, 'rev-parse', 'HEAD')
        // Unanswered for as long as an agent waits for a tool: the call says so, and nothing has gone up.
        const pushing = yield* Effect.forkChild(callTool(access, 'push_tag', { tag: 'v3.0.0' }))
        const asked = yield* card
        yield* TestClock.adjust(TAG_ANSWERED_WITHIN)
        assert.strictEqual(
          yield* Fiber.join(pushing),
          "Asked the person to allow pushing v3.0.0 to origin. Nothing goes up until they do; you'll be told when it's pushed, or if it isn't.",
        )
        assert.strictEqual(git(remote, 'tag', '--list'), '')
        yield* answer(asked.id, 'allow')
        const sql = yield* SqlClient.SqlClient
        yield* until(
          sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${access.threadId} AND body LIKE 'Pushed v3.0.0%'`,
          (rows) => rows.length === 1,
        )
        const [told] = yield* sql<{
          body: string
        }>`SELECT body FROM user_inputs WHERE thread_id = ${access.threadId} AND body LIKE 'Pushed v3.0.0%'`
        assert.strictEqual(told?.body, `Pushed v3.0.0, on ${head.slice(0, 8)}, to origin.`)
        assert.strictEqual(git(remote, 'rev-parse', 'v3.0.0^{commit}'), head)
      }).pipe(Effect.provide(runtime())),
    ),
  )

  it.live('pushes the tag the person was asked about, not what its name came to while they were', () =>
    Effect.gen(function* () {
      const { access, worktree, remote } = yield* leadWithRemote()
      tagged(worktree, 'v4.0.0')
      const asked = git(worktree, 'rev-parse', 'HEAD')
      const pushing = yield* Effect.forkChild(callTool(access, 'push_tag', { tag: 'v4.0.0' }))
      const { id } = yield* card
      git(worktree, 'tag', '-f', 'v4.0.0', 'HEAD~1')
      yield* answer(id, 'allow')
      assert.strictEqual(yield* Fiber.join(pushing), `Pushed v4.0.0, on ${asked.slice(0, 8)}, to origin.`)
      assert.strictEqual(git(remote, 'rev-parse', 'v4.0.0^{commit}'), asked)
    }).pipe(Effect.provide(runtime())),
  )

  it.live.skipIf(process.platform === 'win32')('says a tag is pushed where the remote took it before its answer was lost', () =>
    Effect.gen(function* () {
      const { access, worktree, remote, root } = yield* leadWithRemote()
      receivesBy(root, 'git-receive-pack "$@"\nexit 1')
      tagged(worktree, 'v4.0.0')
      const head = git(worktree, 'rev-parse', 'HEAD')
      assert.strictEqual(yield* allowed(access, 'v4.0.0'), `Pushed v4.0.0, on ${head.slice(0, 8)}, to origin.`)
      assert.strictEqual(git(remote, 'rev-parse', 'v4.0.0^{commit}'), head)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says there is nowhere to push it in a repository with no remote, and asks nothing', () =>
    Effect.gen(function* () {
      const { access, worktree } = yield* leadWithRemote('none')
      tagged(worktree, 'v2.0.0')
      assert.match(yield* callTool(access, 'push_tag', { tag: 'v2.0.0' }), /^althar-repo-\w+ has no remote to push v2\.0\.0 to\.$/)
      const sql = yield* SqlClient.SqlClient
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE kind = 'permission'`, 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('tells the lead what the remote said where it refuses the tag, and what git said where the push failed otherwise', () =>
    Effect.gen(function* () {
      const { access, worktree, remote } = yield* leadWithRemote()
      // The remote turns tags down, as a protected one does: its own words, not git's "pre-receive hook declined".
      const hook = join(remote, 'hooks', 'pre-receive')
      writeFileSync(hook, '#!/bin/sh\necho "Tags are made by the release job" >&2\nexit 1\n')
      chmodSync(hook, 0o755)
      tagged(worktree, 'v2.0.0')
      assert.strictEqual(yield* allowed(access, 'v2.0.0'), 'origin refused v2.0.0: Tags are made by the release job. Tell the person.')
      assert.strictEqual(git(remote, 'tag', '--list'), '')
      // The remote gone: git's own last word.
      removeTreeSync(remote)
      tagged(worktree, 'v2.0.1')
      assert.strictEqual(yield* allowed(access, 'v2.0.1'), 'Pushing v2.0.1 failed: and the repository exists.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says the remote didn’t take the person’s sign-in, where it asks for one git can’t give', () => {
    // A remote that wants a sign-in, as a host's does: git, never prompting, can't give one.
    const server = createServer((_request, response) => {
      response.writeHead(401, { 'WWW-Authenticate': 'Basic realm="tags"' })
      response.end()
    })
    return Effect.gen(function* () {
      yield* Effect.promise(() => new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve)))
      const { port } = server.address() as AddressInfo
      const { access, worktree, root } = yield* leadWithRemote('none')
      git(root, 'remote', 'add', 'origin', `http://127.0.0.1:${port}/meridian/api.git`)
      // No helper of the person's answers for it.
      git(root, 'config', 'credential.helper', '')
      tagged(worktree, 'v2.0.0')
      assert.strictEqual(
        yield* allowed(access, 'v2.0.0'),
        "origin didn't take the person's sign-in, so v2.0.0 wasn't pushed. Tell the person.",
      )
    }).pipe(Effect.ensuring(Effect.sync(() => server.close())), Effect.provide(runtime()))
  })
})

describe('push_tag, on the person’s word in the lead’s thread', () => {
  /** A turn of the lead's, as the host records one: the person's message from the window, or news. Gives its message's id. */
  const turn = (access: Parameters<typeof callTool>[0], origin: 'person' | 'news', body: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE turn_deliveries SET state = 'completed' WHERE thread_id = ${access.threadId} AND state = 'delivered'`
      const accepted = yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: access.threadId,
        body,
        sender: origin === 'person' ? { kind: 'window' } : { kind: 'internal' },
        origin: origin === 'person' ? 'system' : 'news',
        note: true,
      })
      const turnId = yield* newId(Ids.turnDelivery)
      yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
      yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
      return accepted.inputId
    })

  it.live('pushes the lead’s own tag at once, asking nothing, and never on news alone or over the remote’s', () =>
    Effect.gen(function* () {
      const { access, worktree, remote } = yield* leadWithRemote()
      writeFileSync(join(worktree, 'CHANGELOG.md'), '1.0.0\n')
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', 'Release 1.0.0')
      const head = git(worktree, 'rev-parse', 'HEAD')
      git(worktree, 'tag', '-a', 'v1.0.0', '-m', 'Release 1.0.0')

      // News is not the person's word: nothing goes up, and nothing is asked either.
      const heard = yield* turn(access, 'news', 'Checks passed: tag it')
      assert.include(yield* callTool(access, 'push_tag', { tag: 'v1.0.0', message: heard }), "person's message in this turn")
      assert.strictEqual(git(remote, 'tag', '--list'), '')

      // Their word in the thread: it goes up as it was made, annotated, with no card for them to press.
      const message = yield* turn(access, 'person', 'Tag it v1.0.0 and push the tag')
      assert.strictEqual(
        yield* callTool(access, 'push_tag', { tag: 'v1.0.0', message }),
        `Pushed v1.0.0, on ${head.slice(0, 8)}, to origin.`,
      )
      assert.strictEqual(git(remote, 'rev-parse', 'v1.0.0^{commit}'), head)
      assert.strictEqual(git(remote, 'cat-file', '-t', 'v1.0.0'), 'tag')
      // The very tag object made here, not another made of the same name.
      assert.strictEqual(git(remote, 'rev-parse', 'refs/tags/v1.0.0'), git(worktree, 'rev-parse', 'refs/tags/v1.0.0'))
      const sql = yield* SqlClient.SqlClient
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE kind = 'permission'`, 0)
      assert.include(
        (yield* notices(access.threadId)).map((notice) => notice.title),
        `Pushed v1.0.0, on ${head.slice(0, 8)}, to origin.`,
      )
      // Asked again, it is there already.
      assert.include(yield* callTool(access, 'push_tag', { tag: 'v1.0.0', message }), `on ${head.slice(0, 8)} already`)

      // Made again here on another commit, the remote's stays where it is.
      git(worktree, 'tag', '-f', 'v1.0.0', 'HEAD~1')
      const again = yield* turn(access, 'person', 'Push v1.0.0 again')
      assert.include(yield* callTool(access, 'push_tag', { tag: 'v1.0.0', message: again }), "Althar doesn't move it")
      assert.strictEqual(git(remote, 'rev-parse', 'v1.0.0^{commit}'), head)
    }).pipe(Effect.provide(runtime())),
  )

  it.effect.skipIf(process.platform === 'win32')(
    'says it isn’t known whether a tag went up where the remote never answers, and can’t be read after',
    () =>
      onTestClock(
        Effect.gen(function* () {
          const { access, worktree, remote, root } = yield* leadWithRemote()
          // It goes away as the tag is pushed, and nothing comes back.
          receivesBy(root, `mv '${remote}' '${remote}.gone'\nexec sleep 600`)
          git(worktree, 'tag', 'v1.2.0')
          const message = yield* turn(access, 'person', 'Push the v1.2.0 tag')
          const pushing = yield* Effect.forkChild(callTool(access, 'push_tag', { tag: 'v1.2.0', message }))
          yield* until(
            Effect.sync(() => existsSync(`${remote}.gone`)),
            (gone) => gone,
          )
          yield* TestClock.adjust(Duration.minutes(1))
          assert.include(
            yield* Fiber.join(pushing),
            "Althar couldn't tell whether v1.2.0 went up: origin didn't answer in time. Look for it there before you push it again.",
          )
          const sql = yield* SqlClient.SqlClient
          assert.deepStrictEqual(yield* sql`SELECT state FROM mutation_receipts WHERE operation = 'push_tag'`, [{ state: 'uncertain' }])
        }).pipe(Effect.provide(runtime())),
      ),
  )

  it.live('reads where the remote pushes, not where it fetches from, before saying the tag is there', () =>
    Effect.gen(function* () {
      const { access, worktree, remote, root } = yield* leadWithRemote()
      // origin fetches from one place and pushes to another, as a mirror or a fork set up that way does.
      const pushed = mkdtempSync(join(tmpdir(), 'althar-push-'))
      git(pushed, 'init', '-q', '--bare', '-b', 'main')
      git(root, 'config', 'remote.origin.pushurl', pushed)
      writeFileSync(join(worktree, 'CHANGELOG.md'), '1.1.0\n')
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', 'Release 1.1.0')
      const head = git(worktree, 'rev-parse', 'HEAD')
      git(worktree, 'tag', 'v1.1.0')
      // Where it fetches from has the tag already: where it pushes doesn't.
      git(root, 'push', '-q', remote, 'refs/tags/v1.1.0')
      const message = yield* turn(access, 'person', 'Push the v1.1.0 tag')
      assert.strictEqual(
        yield* callTool(access, 'push_tag', { tag: 'v1.1.0', message }),
        `Pushed v1.1.0, on ${head.slice(0, 8)}, to origin.`,
      )
      assert.strictEqual(git(pushed, 'rev-parse', 'v1.1.0^{commit}'), head)
    }).pipe(Effect.provide(runtime())),
  )
})
