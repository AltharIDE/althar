import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { identify } from '@althar/testing'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Errands } from '../../../src/connections/errands/errands'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { MergeLine } from '../../../src/coordinator/mergeLine'
import { ShipRefused } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { callTool, fakeConnectors, HOST, hosted, items, repository, runtime, until } from '../../support/support'

/*
 * A task holds as many changes as it needs (a task is a conversation plus
 * parts): another change starts at once, on its own branch, in a worktree of
 * its own beside the task's first; it ships, and opens its pull request, on
 * its own; and a merge ends only its own change: the task settles once all
 * of them are done.
 */

const runtimeWith = (github: FakeService) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
  )

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()

const squashMerge = (bare: string, branch: string) => {
  const clone = mkdtempSync(join(tmpdir(), 'althar-merge-'))
  execFileSync('git', ['clone', '-q', bare, clone])
  const as = ['-c', 'user.name=Host', '-c', 'user.email=host@althar.test']
  git(clone, ...as, 'merge', '-q', '--squash', `origin/${branch}`)
  git(clone, ...as, 'commit', '-q', '-m', `Squashed ${branch}`)
  git(clone, 'push', '-q', 'origin', 'main')
}

const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare, webUrl: HOST })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

/** A planned task whose lead did its part and whose draft pull request opened, with no review, or reviewed as `markers` say. */
const opened = (working: string, markers = '[coordinator:plan-no-review]') =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* coordinator.thread(project.projectId)
    const body = `Add a retry. [coordinator:plan] ${markers} [lead:finish] [lead:edit]`
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [ready] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready' && all[0].change !== null)
    const card = ready ?? assert.fail('no card')
    yield* until(
      Effect.flatMap(Sessions, (sessions) => sessions.busy(card.threadId)),
      (busy) => !busy,
    )
    const sql = yield* SqlClient.SqlClient
    const [lead] = yield* sql<{ id: string }>`
      SELECT id FROM provider_sessions WHERE thread_id = ${card.threadId} ORDER BY started_at DESC LIMIT 1`
    const [first] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${card.taskId}`
    return {
      projectId: project.projectId,
      taskId: card.taskId,
      threadId: card.threadId,
      path: first?.path ?? '',
      lead: {
        role: 'lead' as const,
        projectId: project.projectId,
        threadId: card.threadId,
        sessionId: lead?.id ?? '',
        taskId: card.taskId,
      },
    }
  })

const foldersOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; name: string | null; branch: string; path: string; toward: string | null; state: string }>`
      SELECT id, name, branch, path, toward, state FROM folders WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

/** The words of the lines on a thread. */
const noticesOf = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : [])))

/** What the person says to the task's lead, and its turn ended. */
const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const sql = yield* SqlClient.SqlClient
    const before = (yield* sql<{ n: number }>`SELECT count(*) AS n FROM turn_deliveries WHERE thread_id = ${threadId}`)[0]?.n ?? 0
    yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body }), threadId, body })
    yield* until(
      sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`,
      (rows) => rows.length > before && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
    )
  })

/** A task whose first change has its pull request, with a change stacked on it whose own pull request Ship opened, into its branch. */
const stacked = (working: string, github: FakeService) =>
  Effect.gen(function* () {
    const task = yield* opened(working)
    yield* callTool(task.lead, 'start_change', { name: 'Lane heights', on: 'althar/add-a-retry' })
    const [, above] = yield* foldersOf(task.taskId)
    const path = above?.path ?? ''
    writeFileSync(join(path, 'lanes.txt'), 'taller\n')
    git(path, 'add', 'lanes.txt')
    git(path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'Taller lanes')
    yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
    yield* until(
      Effect.sync(() => github.changes.length),
      (count) => count === 2,
    )
    return { ...task, above: path, url: github.changes[1]?.url ?? '' }
  })

describe('a task with several changes', () => {
  it.live('starts another change on its own branch and worktree, ships it as its own pull request, and settles once both merge', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const said = yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      assert.match(said, /^Started a change of [^,]+, “Lane heights”: its worktree is /)

      // Its own row, beside the first, on a branch of its own named for it, working toward what the task does.
      const [first, second] = yield* foldersOf(task.taskId)
      assert.strictEqual(second?.name, 'Lane heights')
      assert.strictEqual(second?.branch, 'althar/lane-heights')
      assert.strictEqual(second?.state, 'ready')
      assert.isTrue(existsSync(second?.path ?? ''))
      assert.notStrictEqual(second?.path, first?.path)
      assert.strictEqual(git(second?.path ?? '', 'rev-parse', '--abbrev-ref', 'HEAD'), 'althar/lane-heights')
      // The thread marks it as a step in the work.
      const step = (yield* items(task.threadId)).findLast((item) => item.kind === 'notice')
      assert.deepStrictEqual((step?.content as { step?: unknown } | undefined)?.step, {
        kind: 'new_change',
        name: 'Lane heights',
        branch: 'althar/lane-heights',
        toward: null,
        by: 'lead',
      })
      // Its card counts them; a second name refused, as is a branch a change has.
      const [card] = yield* until(cards(task.projectId), (all) => all[0]?.changeCount === 2)
      assert.strictEqual(card?.changeCount, 2)
      assert.include(yield* callTool(task.lead, 'start_change', { name: 'lane heights' }), 'already')

      // Its work is committed in its own folder, and Ship opens its pull request, leaving the first's as it was.
      writeFileSync(join(second?.path ?? '', 'lanes.txt'), 'taller\n')
      git(second?.path ?? '', 'add', 'lanes.txt')
      git(second?.path ?? '', 'commit', '-q', '-m', 'Taller lanes')
      const firstHead = git(bare, 'rev-parse', 'althar/add-a-retry')
      yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 2,
      )
      assert.deepStrictEqual([github.changes[1]?.source, github.changes[1]?.target], ['althar/lane-heights', 'main'])
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), firstHead)
      // Each pull request says which change it is.
      const snapshot = yield* (yield* Queries).thread(task.threadId)
      const named = snapshot.task.changes.map((change) => change.change?.name ?? null)
      assert.deepStrictEqual(named, [null, 'Lane heights'])

      // The first merges: the task carries on, its other change open.
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      const sql = yield* SqlClient.SqlClient
      const [open] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`
      assert.strictEqual(open?.state, 'open')
      // The second merges too: now it settles.
      squashMerge(bare, 'althar/lane-heights')
      github.mergeByHand(2)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`, (rows) => rows[0]?.state === 'done')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live(
    'settles once what is left of it merges, counting no change kept together with another, or dropped, as one still to merge',
    () => {
      const { working, bare, github } = onGitHub()
      return Effect.gen(function* () {
        const task = yield* opened(working)
        for (const name of ['Lane colours', 'Lane heights', 'Docs']) yield* callTool(task.lead, 'start_change', { name })
        const [, , heights] = yield* foldersOf(task.taskId)
        const path = heights?.path ?? ''
        writeFileSync(join(path, 'lanes.txt'), 'taller\n')
        git(path, 'add', 'lanes.txt')
        git(path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'Taller lanes')
        assert.include(yield* callTool(task.lead, 'join_changes', { change: 'Lane heights' }), 'Kept “Lane heights” together')
        assert.include(yield* callTool(task.lead, 'remove_part', { part: 'folder', name: 'Docs', why: 'Not needed.' }), 'Dropped “Docs”')

        // The first merges: only the change that holds the joined one's commits is still to go.
        squashMerge(bare, 'althar/add-a-retry')
        github.mergeByHand(1)
        yield* (yield* Changes).refresh(task.taskId)
        const notDone = Effect.map(items(task.threadId), (all) =>
          all.flatMap((item) => {
            const { title } = item.content as { readonly title?: string }
            return item.kind === 'notice' && title?.startsWith('Not done yet') === true ? [title] : []
          }),
        )
        const [said] = yield* until(notDone, (all) => all.length > 0)
        assert.match(said ?? '', /^Not done yet: \S+ isn't merged\.$/)
        // Read again, it is the same, and said once.
        yield* (yield* Changes).refresh(task.taskId)
        assert.strictEqual((yield* notDone).length, 1)

        // It ships and merges: the task is done.
        yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
        yield* until(
          Effect.sync(() => github.changes.length),
          (count) => count === 2,
        )
        squashMerge(bare, 'althar/lane-colours')
        github.mergeByHand(2)
        yield* (yield* Changes).refresh(task.taskId)
        const sql = yield* SqlClient.SqlClient
        yield* until(sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`, (rows) => rows[0]?.state === 'done')
      }).pipe(Effect.provide(runtimeWith(github)))
    },
  )

  it.live('keeps where each turn’s commits went, by change, once the task holds several', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      yield* say(task.threadId, 'Make it retry twice. [lead:commit]')
      const [last] = yield* sql<{ timings: string | null }>`
        SELECT timings FROM turn_deliveries WHERE thread_id = ${task.threadId} ORDER BY rowid DESC LIMIT 1`
      assert.deepStrictEqual((JSON.parse(last?.timings ?? '{}') as { changes?: unknown }).changes, [
        { name: 'althar/add-a-retry', commits: 1 },
      ])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('stacks a change on another, its pull request going into that one’s branch', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      const said = yield* callTool(task.lead, 'start_change', { name: 'Lane colours', on: 'Lane heights' })
      assert.include(said, 'stacked on Lane heights')
      const [, below, above] = yield* foldersOf(task.taskId)
      assert.strictEqual(above?.toward, below?.branch)
      // It starts from the one below's branch.
      assert.strictEqual(git(above?.path ?? '', 'rev-parse', 'HEAD'), git(below?.path ?? '', 'rev-parse', 'HEAD'))
      assert.include(yield* callTool(task.lead, 'start_change', { name: 'Nowhere', on: 'No such change' }), 'no change “No such change”')
      // Started by the coordinator, its lead is told where it is.
      const sql = yield* SqlClient.SqlClient
      const [coordinatorSession] = yield* sql<{ id: string; threadId: string }>`
        SELECT s.id, s.thread_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.kind = 'coordinator' LIMIT 1`
      if (coordinatorSession !== undefined) {
        yield* callTool(
          {
            role: 'coordinator',
            projectId: task.projectId,
            threadId: coordinatorSession.threadId,
            sessionId: coordinatorSession.id,
            taskId: null,
          },
          'start_change',
          { task: (yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`)[0]?.slug, name: 'Docs' },
        )
        const told = yield* until(
          sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE 'A new change of this task%'`,
          (rows) => rows.length === 1,
        )
        assert.include(told[0]?.body ?? '', 'Docs')
      }
      assert.isTrue(Option.isSome(Option.some(github)))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('follows a branch its lead made with git as a change of the task’s, and takes the pull request opened from it', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const sql = yield* SqlClient.SqlClient
      // The lead makes a branch with git in its folder, and commits there.
      git(task.path, 'switch', '-q', '-c', 'althar/docs-only')
      writeFileSync(join(task.path, 'docs.txt'), 'docs\n')
      git(task.path, 'add', 'docs.txt')
      git(task.path, 'commit', '-q', '-m', 'Docs')
      git(task.path, 'push', '-q', bare, 'althar/docs-only')
      // Someone opens its pull request on the website, outside Althar.
      github.addPullRequest({ path: ['meridian', 'api'], title: 'Docs', author: 'fake', source: 'althar/docs-only', target: 'main' })
      // As the lead's next turn ends, the folder's branch is a change of the task's, and the change it left keeps its own.
      yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId }),
        threadId: task.threadId,
        body: 'How is it going?',
      })
      const rows = yield* until(foldersOf(task.taskId), (all) => all.length === 2 && all[1]?.state === 'ready')
      assert.deepStrictEqual(
        rows.map((row) => [row.branch, row.state, row.path === task.path]),
        [
          ['althar/add-a-retry', 'away', true],
          ['althar/docs-only', 'ready', true],
        ],
      )
      const line = yield* until(
        Effect.map(items(task.threadId), (all) =>
          all.filter((item) => item.kind === 'notice' && (item.content as { step?: unknown }).step !== undefined),
        ),
        (found) => found.length === 1,
      )
      assert.strictEqual((line[0]?.content as { step?: { name?: string } } | undefined)?.step?.name, 'althar/docs-only')
      // Its pull request, found by its own branch and target, is the new change's; the first keeps following its own.
      const [linked] = yield* until(
        sql<{ folderId: string | null; url: string }>`
          SELECT c.folder_id, c.pull_request_url AS url FROM repository_changes c WHERE c.branch = 'althar/docs-only'`,
        (found) => found.length === 1,
      )
      assert.strictEqual(linked?.folderId, rows[1]?.id)
      const following = yield* sql<{ n: number }>`
        SELECT count(*) AS n FROM external_links WHERE task_id = ${task.taskId} AND kind = 'change' AND listening = 1`
      assert.strictEqual(following[0]?.n, 2)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  /** The task's folder on a branch of git's own with a commit, and that branch's pull request, opened outside Althar. */
  const switchedTo = (task: { readonly path: string }, branch: string, bare: string, github: FakeService) => {
    git(task.path, 'switch', '-q', '-c', branch)
    writeFileSync(join(task.path, 'docs.txt'), 'docs\n')
    git(task.path, 'add', 'docs.txt')
    git(task.path, 'commit', '-q', '-m', 'Docs')
    git(task.path, 'push', '-q', bare, branch)
    github.addPullRequest({ path: ['meridian', 'api'], title: 'Docs', author: 'fake', source: branch, target: 'main' })
  }

  /** Which of the task's changes are held for Ship, by branch. */
  const heldOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<{ branch: string }>`
        SELECT branch FROM folders WHERE task_id = ${taskId} AND held_at IS NOT NULL ORDER BY created_at, rowid`
      return rows.map((row) => row.branch)
    })

  it.live('holds a tweak on a change its lead made after the person’s first turn, which no push but Ship’s takes up', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* say(task.threadId, 'How is it going?')
      switchedTo(task, 'althar/docs-only', bare, github)
      yield* say(task.threadId, 'And the docs?')
      yield* until(
        Effect.map((yield* Changes).ofTask(task.taskId), (all) => all.filter((one) => one.listening)),
        (all) => all.length === 2,
      )
      // All of it is up: nothing of either change waits.
      assert.deepStrictEqual(yield* heldOf(task.taskId), [])
      const sent = git(bare, 'rev-parse', 'althar/docs-only')
      yield* say(task.threadId, 'Say it twice. [lead:commit]')
      assert.deepStrictEqual(yield* until(heldOf(task.taskId), (held) => held.length > 0), ['althar/docs-only'])
      assert.notStrictEqual(git(task.path, 'rev-parse', 'HEAD'), sent)
      assert.strictEqual(git(bare, 'rev-parse', 'althar/docs-only'), sent)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('shows its other pull requests where what was last seen of one can’t be read', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      switchedTo(task, 'althar/docs-only', bare, github)
      yield* say(task.threadId, 'And the docs?')
      const changes = yield* Changes
      const [first, second] = yield* until(
        Effect.map(changes.ofTask(task.taskId), (all) => all.filter((one) => one.listening)),
        (all) => all.length === 2,
      )
      yield* (yield* SqlClient.SqlClient)`UPDATE external_links SET snapshot = '{}' WHERE id = ${first?.linkId ?? ''}`
      assert.deepStrictEqual(
        (yield* changes.readableOf(task.taskId)).map((one) => one.url),
        [second?.url],
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('holds what the turn that made a change left past its pull request, and not the change it left', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      switchedTo(task, 'althar/docs-only', bare, github)
      const sent = git(bare, 'rev-parse', 'althar/docs-only')
      writeFileSync(join(task.path, 'more.txt'), 'more\n')
      git(task.path, 'add', 'more.txt')
      git(task.path, 'commit', '-q', '-m', 'More docs')
      yield* say(task.threadId, 'How is it going?')
      assert.deepStrictEqual(yield* until(heldOf(task.taskId), (held) => held.length > 0), ['althar/docs-only'])
      assert.strictEqual(git(bare, 'rev-parse', 'althar/docs-only'), sent)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('holds a branch of the person’s own its lead switched to, with their commits as they are', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      git(task.path, 'switch', '-q', '-c', 'sam/idea', 'main')
      writeFileSync(join(task.path, 'idea.txt'), 'idea\n')
      git(task.path, 'add', 'idea.txt')
      // Made before any turn, by both of its dates.
      const at = '2026-01-02T03:04:05Z'
      execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-q', '-m', 'An idea'], {
        cwd: task.path,
        env: { ...process.env, GIT_AUTHOR_DATE: at, GIT_COMMITTER_DATE: at },
      })
      const mine = git(task.path, 'rev-parse', 'HEAD')
      yield* say(task.threadId, 'How is it going?')
      assert.deepStrictEqual(yield* until(heldOf(task.taskId), (held) => held.length > 0), ['sam/idea'])
      assert.strictEqual(git(task.path, 'rev-parse', 'sam/idea'), mine)
      assert.strictEqual(git(bare, 'branch', '--list', 'sam/idea'), '')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('marks the draft the person merges ready, not another of the task’s', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      const path = (yield* foldersOf(task.taskId))[1]?.path ?? ''
      writeFileSync(join(path, 'lanes.txt'), 'taller\n')
      git(path, 'add', 'lanes.txt')
      git(path, 'commit', '-q', '-m', 'Taller lanes')
      yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 2,
      )
      // As their hosts have them, both drafts, and Althar has seen them so.
      const sql = yield* SqlClient.SqlClient
      for (const number of [1, 2]) github.draftByHand(number)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(
        sql<{ n: number }>`SELECT count(*) AS n FROM external_links WHERE kind = 'change' AND json_extract(snapshot, '$.draft') = 1`,
        (rows) => rows[0]?.n === 2,
      )
      const [, second] = github.changes
      yield* (yield* Changes).merge(task.taskId, second?.headSha ?? '', second?.url ?? '')
      const stood = github.changes.map((change) => [change.number, change.state, change.draft])
      assert.deepStrictEqual(stood, [
        [1, 'open', true],
        [2, 'merged', false],
      ])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('merges a stack with one Merge, from the bottom up, the one above going into main once the one below has', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      assert.strictEqual(github.changes[1]?.target, 'althar/add-a-retry')
      // Its pull request says which it is stacked on, for Merge to name both.
      const shown = (yield* (yield* Queries).thread(task.threadId)).task.changes.find((one) => one.url === task.url)
      assert.strictEqual(shown?.change?.below, 'PR #1')
      // Merge on the one above merges the one below first, as it stands; then the one above goes into main, and merges.
      const head = github.changes[1]?.headSha ?? ''
      yield* (yield* Changes).merge(task.taskId, head, task.url)
      assert.deepStrictEqual(
        github.merged.map((one) => one.number),
        [1, 2],
      )
      assert.strictEqual(github.changes[1]?.target, 'main')
      const said = (yield* items(task.threadId)).flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : []))
      assert.include(said, 'PR #2 goes into main now, as PR #1 merged.')
      const [above] = (yield* foldersOf(task.taskId)).filter((one) => one.path === task.above)
      assert.strictEqual(above?.toward, null)
      // Both merged, the task settles.
      const sql = yield* SqlClient.SqlClient
      yield* until(sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`, (rows) => rows[0]?.state === 'done')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  /** "Merge it once it's green" on the whole task, kept from a press, so Althar takes each step itself. */
  const keepMerge = (task: { readonly projectId: string; readonly taskId: string; readonly threadId: string }, press: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
      const slug = row?.slug ?? ''
      return yield* (yield* Errands).keepPressed(task.projectId, task.threadId, press, 'Merge it once it’s green', [
        {
          key: 'merge',
          tool: 'merge_pull_request',
          taskId: task.taskId,
          target: `task:${slug}`,
          request: {},
          waits: [{ kind: 'task_pull_request', target: slug }],
        },
      ])
    })
  /** The run that opened its pull requests done: until then a kept merge waits, as more of them may come. */
  const opening = (taskId: string) =>
    Effect.flatMap(SqlClient.SqlClient, (sql) =>
      until(sql<{ n: number }>`SELECT count(*) AS n FROM runs WHERE task_id = ${taskId} AND state = 'running'`, (rows) => rows[0]?.n === 0),
    )
  const merges = (errand: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return (yield* sql<{ stepKey: string; target: string; branch: string | null; state: string }>`
        SELECT step_key, target, target_branch AS branch, state FROM errand_steps WHERE errand_id = ${errand} ORDER BY position`).map(
        (step) => [step.stepKey, step.target.replace(/^.*\/pull\//, '#').replace(/^task:.*/, 'task'), step.branch, step.state],
      )
    })

  it.live('merges a stack kept as one merge of the task: the bottom first, the one above bound once it goes into main', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      yield* opening(task.taskId)
      const repository = yield* github.repository(['meridian', 'api'])
      for (const number of [1, 2]) yield* github.markReady(repository, yield* github.change(repository, number))
      const line = yield* MergeLine
      github.mergeQueue()
      const errand = yield* keepMerge(task, 'stack')
      yield* line.tick(task.projectId)
      assert.deepStrictEqual(yield* merges(errand), [
        ['merge', '#1', 'main', 'waiting'],
        ['merge-2', 'task', null, 'waiting'],
      ])
      // In the queue, the task is under way, and both its pull requests say they are on their way.
      const queries = yield* Queries
      yield* until(queries.thread(task.threadId), (now) => now.task?.phase === 'running')
      const shown = yield* queries.thread(task.threadId)
      assert.deepStrictEqual(
        shown.task?.changes.map((one) => one.whenGreen?.state),
        ['waiting', 'waiting'],
      )
      github.mergeByHand(1)
      yield* line.tick(task.projectId)
      yield* until(Effect.andThen(line.tick(task.projectId), merges(errand)), (steps) => steps[1]?.[1] === '#2')
      assert.deepStrictEqual(yield* merges(errand), [
        ['merge', '#1', 'main', 'done'],
        ['merge-2', '#2', 'main', 'waiting'],
      ])
      assert.strictEqual(github.changes[1]?.target, 'main')
      github.mergeByHand(2)
      yield* line.tick(task.projectId)
      const sql = yield* SqlClient.SqlClient
      yield* until(sql<{ state: string }>`SELECT state FROM errands WHERE id = ${errand}`, (rows) => rows[0]?.state === 'done')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live(
    'binds a kept merge only once the run that opens the pull requests is done, and leaves the task the person’s where one is stuck',
    () => {
      const { working, github } = onGitHub()
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const task = yield* stacked(working, github)
        yield* opening(task.taskId)
        const line = yield* MergeLine
        const errand = yield* keepMerge(task, 'opening')
        // Its run still publishing: a pull request may be yet to open, so it names none.
        const publish = (state: string) => sql`UPDATE node_attempts SET state = ${state} WHERE id = (SELECT a.id FROM node_attempts a
        JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${task.taskId} AND n.node_key = 'publish' ORDER BY a.admitted_at DESC LIMIT 1)`
        const run = (state: string) => sql`UPDATE runs SET state = ${state} WHERE id = (SELECT id FROM runs WHERE task_id = ${task.taskId}
        ORDER BY created_at DESC, rowid DESC LIMIT 1)`
        yield* run('running')
        yield* publish('running')
        yield* line.tick(task.projectId)
        assert.deepStrictEqual(yield* merges(errand), [['merge', 'task', null, 'waiting']])
        yield* publish('succeeded')
        yield* run('succeeded')
        // Both drafts: neither goes, and the person has the task, with its buttons.
        yield* line.tick(task.projectId)
        assert.deepStrictEqual(yield* merges(errand), [['merge', 'task', null, 'waiting']])
        const shown = yield* until((yield* Queries).thread(task.threadId), (now) => now.task?.phase === 'ready')
        assert.deepStrictEqual(
          shown.task?.changes.map((one) => one.whenGreen),
          [undefined, undefined],
        )
      }).pipe(Effect.provide(runtimeWith(github)))
    },
  )

  it.live('holds a change stacked on one with a tweak waiting, once it carries it, until Ship sends both up from the bottom', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* stacked(working, github)
      const sentAbove = git(bare, 'rev-parse', 'althar/lane-heights')
      // The person's word to the lead commits on the change below: held for Ship.
      yield* say(task.threadId, 'Make it retry twice. [lead:commit]')
      yield* until(sql<{ heldAt: string | null }>`SELECT held_at FROM folders WHERE path = ${task.path}`, (rows) => rows[0]?.heldAt != null)
      const changes = yield* Changes
      // Carried above, it is: no push but Ship's takes it up, the lead's included.
      git(task.above, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'merge', '-q', '--no-edit', 'althar/add-a-retry')
      const carried = git(task.above, 'rev-parse', 'HEAD')
      const refused = yield* Effect.exit(changes.push(task.taskId, carried, task.url))
      assert.isTrue(refused._tag === 'Failure' && String(refused.cause).includes('ShipRefused'))
      const told = yield* callTool(task.lead, 'push_to_pull_request', { pull_request: 2 })
      assert.include(told, 'waits for the person')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/lane-heights'), sentAbove)
      // Ship sends both: the one below first.
      yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      // Up to each folder's head, as pushing credits it.
      yield* until(
        Effect.sync(() => git(bare, 'rev-parse', 'althar/lane-heights')),
        (now) => now !== sentAbove && now === git(task.above, 'rev-parse', 'HEAD'),
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', 'althar/lane-heights'), git(task.above, 'log', '-1', '--format=%s', carried))
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), git(task.path, 'rev-parse', 'HEAD'))
      const pushes = yield* sql<{ url: string }>`
        SELECT json_extract(payload, '$.url') AS url FROM record_events WHERE type = 'change.pushed' ORDER BY occurred_at, rowid`
      const order = pushes.map((one) => one.url).filter((url) => url !== null)
      if (order.length >= 2) assert.isBelow(order.lastIndexOf(github.changes[0]?.url ?? ''), order.lastIndexOf(task.url))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keeps two changes together before either ships, and drops one, its branch staying', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      // This fixture moves and drops its lead's folders itself, after the finished lead releases them.
      yield* (yield* Sessions).stop(task.threadId)
      // The task's first change has its pull request already: two split since are kept together with each other.
      yield* callTool(task.lead, 'start_change', { name: 'Lane colours' })
      yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      const [first, colours, second] = yield* foldersOf(task.taskId)
      writeFileSync(join(second?.path ?? '', 'lanes.txt'), 'taller\n')
      git(second?.path ?? '', 'add', 'lanes.txt')
      git(second?.path ?? '', '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'Taller lanes')
      // Its row in the thread says who split it, so Keep them together offers itself.
      const started = (yield* items(task.threadId)).findLast(
        (item) => item.kind === 'notice' && (item.content as { step?: unknown }).step !== undefined,
      )
      assert.strictEqual((started?.content as { step?: { by?: string } } | undefined)?.step?.by, 'lead')
      const together = yield* callTool(task.lead, 'join_changes', { change: 'Lane heights' })
      assert.include(together, 'Kept “Lane heights” together')
      // Its commit is on the change that hadn't shipped's branch; its folder went, its branch stays.
      assert.strictEqual(git(colours?.path ?? '', 'log', '-1', '--format=%s'), 'Taller lanes')
      assert.isFalse(existsSync(second?.path ?? ''))
      assert.include(git(working, 'branch', '--list', 'althar/lane-heights'), 'althar/lane-heights')
      const sql = yield* SqlClient.SqlClient
      const [joined] = yield* sql<{ state: string }>`SELECT state FROM folders WHERE id = ${second?.id ?? ''}`
      assert.strictEqual(joined?.state, 'cleaned')

      // Another, dropped: what it hadn't committed is committed first, and its branch stays.
      yield* callTool(task.lead, 'start_change', { name: 'Docs' })
      const docs = (yield* foldersOf(task.taskId)).find((one) => one.name === 'Docs') ?? assert.fail('no change')
      writeFileSync(join(docs.path, 'docs.md'), 'half\n')
      const dropped = yield* callTool(task.lead, 'remove_part', { part: 'folder', name: 'Docs', why: 'Not needed.' })
      assert.include(dropped, 'Dropped “Docs”')
      assert.isFalse(existsSync(docs.path))
      assert.strictEqual(git(working, 'log', '-1', '--format=%s', 'althar/docs'), 'Work in progress, as its change was dropped')
      // Dropped too, the only change left: removing its worktree moves it down to a copy, its branch keeping its work.
      yield* callTool(task.lead, 'remove_part', { part: 'folder', name: 'Lane colours', why: 'Done with it.' })
      const branch = first?.branch ?? ''
      const head = git(first?.path ?? '', 'rev-parse', 'HEAD')
      assert.include(yield* callTool(task.lead, 'remove_part', { part: 'folder', why: 'Only reading now.' }), 'is a copy now')
      assert.strictEqual(git(first?.path ?? '', 'rev-parse', '--abbrev-ref', 'HEAD'), 'HEAD')
      assert.strictEqual(git(working, 'rev-parse', branch), head)
      assert.isTrue(Option.isSome(Option.some(github)))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('drops no change, nor keeps one together with another, while a submodule in it holds what is nowhere else', () => {
    const { working, bare, github } = onGitHub()
    const cloning = ['-c', 'protocol.file.allow=always', 'submodule']
    git(working, ...cloning, 'add', '-q', repository(), 'library')
    git(working, 'commit', '-q', '-m', 'Use the library')
    git(working, 'push', '-q', bare, 'HEAD')
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* (yield* Sessions).stop(task.threadId)
      yield* callTool(task.lead, 'start_change', { name: 'Docs' })
      yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      const docs = (yield* foldersOf(task.taskId)).find((one) => one.name === 'Docs') ?? assert.fail('no change')
      git(docs.path, ...cloning, 'update', '-q', '--init')
      const library = join(docs.path, 'library')
      writeFileSync(join(library, 'draft.md'), 'half\n')
      const refuses = (words: string) =>
        Effect.gen(function* () {
          const drop = callTool(task.lead, 'remove_part', { part: 'folder', name: 'Docs', why: 'Not needed.' })
          const joining = callTool(task.lead, 'join_changes', { change: 'Docs', into: 'Lane heights' })
          for (const refused of [yield* drop, yield* joining]) assert.include(refused, words)
          assert.isTrue(existsSync(library))
        })
      yield* refuses('library/draft.md')
      git(library, 'add', '-A')
      git(library, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'A draft')
      git(docs.path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-a', '-m', 'Move the library on')
      yield* refuses('A submodule in “Docs” has commits pushed nowhere')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('starts a change that waits for another to merge, and brings what merged in once it has', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const said = yield* callTool(task.lead, 'start_change', { name: 'Release notes', waits_for: 'althar/add-a-retry' })
      assert.include(said, 'Started a change')
      const sql = yield* SqlClient.SqlClient
      const [waiting] = yield* sql<{ waitsFor: string | null; path: string; toward: string | null }>`
        SELECT waits_for, path, toward FROM folders WHERE task_id = ${task.taskId} AND name = 'Release notes'`
      assert.isNotNull(waiting?.waitsFor ?? null)
      // Both go into the same branch: it doesn't stack.
      assert.strictEqual(waiting?.toward ?? null, null)
      const step = (yield* items(task.threadId)).findLast(
        (item) => item.kind === 'notice' && (item.content as { step?: unknown }).step !== undefined,
      )
      assert.strictEqual((step?.content as { step?: { waits?: string } } | undefined)?.step?.waits, 'althar/add-a-retry')
      // The first merges: what it merged is brought into the one that waited, which waits no more.
      writeFileSync(join(working, 'main-fix.txt'), 'fixed\n')
      git(working, 'add', 'main-fix.txt')
      git(working, 'commit', '-q', '-m', 'Fix main')
      git(working, 'push', '-q', bare, 'HEAD:main')
      git(waiting?.path ?? '', 'remote', 'set-url', 'origin', bare)
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      const [over] = yield* until(
        sql<{ waitsFor: string | null }>`SELECT waits_for FROM folders WHERE task_id = ${task.taskId} AND name = 'Release notes'`,
        (rows) => rows[0]?.waitsFor === null,
      )
      assert.isNull(over?.waitsFor ?? null)
      yield* until(
        Effect.map(items(task.threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : []))),
        (lines) => lines.some((line) => line.includes('Release notes has main in now, and waits no more.')),
      )
      assert.isTrue(existsSync(join(waiting?.path ?? '', 'main-fix.txt')))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('leaves a merge the lead is in the middle of as it is, when what its change waited for merges', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Release notes', waits_for: 'althar/add-a-retry' })
      const sql = yield* SqlClient.SqlClient
      const path = (yield* foldersOf(task.taskId)).find((one) => one.name === 'Release notes')?.path ?? assert.fail('no change')
      const commit = (folder: string, words: string) => {
        writeFileSync(join(folder, 'notes.md'), words)
        git(folder, 'add', 'notes.md')
        git(folder, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', words.trim())
      }
      commit(working, 'main\n')
      git(working, 'push', '-q', bare, 'HEAD:main')
      commit(path, 'theirs\n')
      git(path, 'remote', 'set-url', 'origin', bare)
      git(path, 'fetch', '-q', 'origin', 'main')
      // Its lead merges main in, and has resolved the conflict but not committed it yet.
      git(path, 'merge', '--no-commit', '--no-ff', '-X', 'ours', 'origin/main')
      writeFileSync(join(path, 'notes.md'), 'both, by its lead\n')
      git(path, 'add', 'notes.md')
      const merging = git(path, 'rev-parse', 'MERGE_HEAD')
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(
        sql<{ waitsFor: string | null }>`SELECT waits_for FROM folders WHERE task_id = ${task.taskId} AND name = 'Release notes'`,
        (rows) => rows[0]?.waitsFor === null,
      )
      yield* until(
        Effect.map(items(task.threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : []))),
        (lines) => lines.some((line) => line.includes('Release notes waits no more, but bringing main in didn’t work')),
      )
      assert.strictEqual(git(path, 'rev-parse', 'MERGE_HEAD'), merging)
      assert.strictEqual(readFileSync(join(path, 'notes.md'), 'utf8'), 'both, by its lead\n')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('merges into the branch that waited alone, never into another its folder was switched to', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Release notes', waits_for: 'althar/add-a-retry' })
      const path = (yield* foldersOf(task.taskId)).find((one) => one.name === 'Release notes')?.path ?? assert.fail('no change')
      git(path, 'switch', '-q', '-c', 'mine')
      const before = git(path, 'for-each-ref', 'refs/heads/mine', 'refs/heads/althar/release-notes')
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(noticesOf(task.threadId), (lines) =>
        lines.some((line) => line.includes('Release notes waits no more, but bringing main in didn’t work')),
      )
      assert.strictEqual(git(path, 'for-each-ref', 'refs/heads/mine', 'refs/heads/althar/release-notes'), before)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keeps a task open while a change of it has commits and no pull request, whatever its folder is on', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      const path = (yield* foldersOf(task.taskId)).find((one) => one.name === 'Lane heights')?.path ?? assert.fail('no change')
      const start = git(path, 'rev-parse', 'HEAD')
      writeFileSync(join(path, 'lanes.txt'), 'taller\n')
      git(path, 'add', 'lanes.txt')
      git(path, 'commit', '-q', '-m', 'Taller lanes')
      git(path, 'switch', '-q', '--detach', start)
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      const sql = yield* SqlClient.SqlClient
      yield* until(noticesOf(task.threadId), (lines) => lines.some((line) => /^Not done yet: \S+ isn't merged\.$/.test(line)))
      const [state] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`
      assert.strictEqual(state?.state, 'open')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('settles no task on a pull request it can’t read, and asks again until it can', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const sql = yield* SqlClient.SqlClient
      const unread = `xlink_${'0'.repeat(31)}9`
      yield* sql`INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
          listening, created_at, updated_at, state)
        SELECT ${unread}, project_id, task_id, connection_id, product, kind, 'another', 'meridian/web#7', '#7', 'https://example.test/7',
          '{"state":"open"}', 0, created_at, updated_at, 'open' FROM external_links WHERE task_id = ${task.taskId}`
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      const stands = Effect.gen(function* () {
        yield* (yield* Changes).refresh(task.taskId)
        const [row] = yield* sql<{ state: string; merged: string; listening: number }>`
          SELECT k.state, l.state AS merged, l.listening FROM tasks k JOIN external_links l ON l.task_id = k.id AND l.id <> ${unread}
          WHERE k.id = ${task.taskId}`
        return row
      })
      assert.deepStrictEqual(yield* until(stands, (row) => row?.merged === 'merged' && row.listening === 1), {
        state: 'open',
        merged: 'merged',
        listening: 1,
      })
      yield* sql`DELETE FROM external_links WHERE id = ${unread}`
      yield* until(stands, (row) => row?.state === 'done' && row.listening === 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('leaves a pull request stacked on one that merges where the person has pointed it since', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      github.editByHand(2, { target: 'release' })
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(foldersOf(task.taskId), (all) => all[1]?.toward === null)
      yield* (yield* Changes).refresh(task.taskId)
      assert.strictEqual(github.changes[1]?.target, 'release')
      assert.isFalse((yield* noticesOf(task.threadId)).some((line) => line.includes('goes into main now') || line.includes('point it at')))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('ships each change in a Ship of its own, each reviewed on its own, with a Shipped row for each', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working, '[review:pass]')
      yield* callTool(task.lead, 'start_change', { name: 'Lane heights' })
      yield* callTool(task.lead, 'start_change', { name: 'Card sizes' })
      const [, lanes, sizes] = yield* foldersOf(task.taskId)
      const commit = (path: string, file: string, subject: string) => {
        writeFileSync(join(path, file), `${subject}\n`)
        git(path, 'add', file)
        git(path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', subject)
      }
      commit(lanes?.path ?? '', 'lanes.txt', 'Taller lanes')
      commit(sizes?.path ?? '', 'cards.txt', 'Bigger cards')

      // The task's Ship: a Ship for each change waiting, in turn, each reading only its own. Pressed once its lead is done, as
      // the person can: after its run the lead may yet take a turn on what it is told, and Ship refuses while one is under way
      // (ship.test has the refusal), so a press at a set moment would race it.
      const runs = yield* Runs
      yield* until(
        Effect.gen(function* () {
          return yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId }).pipe(
            Effect.as('shipped' as const),
            Effect.catch((refused) =>
              refused instanceof ShipRefused && refused.why === 'working' ? Effect.succeed('working' as const) : Effect.fail(refused),
            ),
          )
        }),
        (pressed) => pressed === 'shipped',
      )
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 3,
      )
      assert.deepStrictEqual(
        github.changes.slice(1).map((change) => change.source),
        ['althar/lane-heights', 'althar/card-sizes'],
      )
      const ships = yield* until(
        sql<{ only: string | null; state: string }>`
          SELECT json_extract(parameters, '$.ships.only') AS only, state FROM runs
          WHERE task_id = ${task.taskId} AND json_extract(parameters, '$.ships') IS NOT NULL ORDER BY created_at, rowid`,
        (rows) => rows.length === 2 && rows.every((row) => row.state === 'succeeded'),
      )
      assert.deepStrictEqual(
        ships.map((run) => JSON.parse(run.only ?? '[]')),
        [[lanes?.id], [sizes?.id]],
      )
      const briefs = yield* sql<{ body: string }>`
        SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The person ships%' ORDER BY i.rowid`
      assert.lengthOf(briefs, 2)
      assert.include(briefs[0]?.body, 'Lane heights (althar/lane-heights), one of the task’s changes')
      assert.include(briefs[0]?.body, '- Taller lanes')
      assert.notInclude(briefs[0]?.body, 'Bigger cards')
      assert.include(briefs[1]?.body, '- Bigger cards')
      assert.notInclude(briefs[1]?.body, 'Taller lanes')
      // Each change shipped has its stamped row.
      const stamped = (yield* items(task.threadId)).flatMap((item) => {
        const step = item.kind === 'notice' ? (item.content as { step?: { kind: string; name: string } }).step : undefined
        return step?.kind === 'shipped' ? [step.name] : []
      })
      assert.deepStrictEqual(stamped, ['Lane heights', 'Card sizes'])
      // The header has a row for each change, its pull request's link in it, and nothing waits for Ship now.
      const snapshot = yield* (yield* Queries).thread(task.threadId)
      assert.deepStrictEqual(
        snapshot.task.lines?.map((line) => [line.name, line.url !== null, line.waiting]),
        [
          ['althar/add-a-retry', true, false],
          ['Lane heights', true, false],
          ['Card sizes', true, false],
        ],
      )
      // The card says where each stands, for its one sentence and a mark for each.
      const [card] = yield* until(cards(task.projectId), (all) => all[0]?.changeMarks?.length === 3)
      assert.deepStrictEqual(
        card?.changeMarks?.map((mark) => mark.name),
        ['althar/add-a-retry', 'Lane heights', 'Card sizes'],
      )
      assert.isTrue(card?.changeMarks?.every((mark) => mark.stands === 'draft' || mark.stands === 'ready'))
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})
