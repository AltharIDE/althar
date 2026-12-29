import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { vi } from 'vitest'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import * as spawner from '../../../src/kit/machine/spawner'
import { callTool, fakeConnectors, HOST, hosted, items, runtime, until } from '../../support/support'

/*
 * The edges of moving a running task between a worktree and Local (a task is
 * a conversation plus parts, "Moving between a worktree and Local"): one
 * change at a time is Local, and one there can't be dropped or have its
 * worktree removed; a checkout with the person's
 * changes, or another task holding it, holds a move, said once for as long
 * as it holds for the same reason; and a checkout left detached goes back to
 * the commit it was on.
 */

const runtimeWith = (github: FakeService) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
  )

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()
const as = ['-c', 'user.name=Person', '-c', 'user.email=person@althar.test']

const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  return { working, bare, github }
}

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

/** A planned task whose lead did its part in a worktree and whose draft pull request opened, with no review. */
const opened = (working: string) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* coordinator.thread(project.projectId)
    const body = 'Add a retry. [coordinator:plan] [coordinator:plan-no-review] [lead:finish] [lead:edit]'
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
    return {
      projectId: project.projectId,
      taskId: card.taskId,
      threadId: card.threadId,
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
    return yield* sql<{
      name: string | null
      kind: string | null
      path: string
      branch: string
      movingTo: string | null
      returnsTo: string | null
    }>`SELECT name, kind, path, branch, moving_to, returns_to FROM folders WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

const changeOf = (taskId: string, name: string | null) =>
  Effect.map(foldersOf(taskId), (all) => all.find((one) => one.name === name) ?? assert.fail(`no change ${name}`))

const notices = (threadId: string) =>
  Effect.map(items(threadId), (all) =>
    all.flatMap((item) =>
      item.kind === 'notice' ? [{ title: String(item.content.title), description: item.content.description as string | null }] : [],
    ),
  )

const move = (taskId: string, to: 'worktree' | 'checkout', change?: string) =>
  Effect.gen(function* () {
    const runs = yield* Runs
    return yield* runs.move({
      envelope: yield* Runtime.envelope('task.move', { taskId, to }),
      taskId,
      to,
      ...(change === undefined ? {} : { change }),
    })
  })

/** How many times a move was kept waiting, by what the folders' records say. */
const waitsKept = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ why: string }>`
      SELECT json_extract(e.payload, '$.why') AS why FROM record_events e JOIN folders w ON w.id = e.aggregate_id
      WHERE w.task_id = ${taskId} AND e.type = 'folder.move_waits' ORDER BY e.rowid`,
  )

describe('moving one of a task’s changes', () => {
  it.live('moves to Local where git would remove only part of a busy worktree, preserving its commits', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const before = yield* changeOf(task.taskId, null)
      const head = git(before.path, 'rev-parse', 'HEAD')
      const spawn = spawner.startApart
      let attempts = 0
      const mocked = vi.spyOn(spawner, 'startApart').mockImplementation((...args) => {
        const [command] = args
        // Git would delete what it can and forget the rest: asked only once the folder is gone from its place.
        if (command.command === 'git' && command.args.includes('remove') && command.args.includes(before.path) && existsSync(before.path)) {
          attempts++
          return {
            result: Promise.resolve({
              code: 128,
              signal: null,
              error: null,
              over: false,
              stdout: '',
              stderr: attempts === 1 ? 'Permission denied' : `'${before.path}' is not a working tree`,
            }),
            stop: () => undefined,
          }
        }
        return spawn(...args)
      })
      const moved = yield* move(task.taskId, 'checkout').pipe(Effect.ensuring(Effect.sync(() => mocked.mockRestore())))
      assert.deepStrictEqual(moved, { kind: 'moved' })
      assert.strictEqual(attempts, 0)
      assert.isFalse(existsSync(before.path))
      assert.strictEqual((yield* changeOf(task.taskId, null)).kind, 'checkout')
      assert.strictEqual(git(working, 'rev-parse', 'HEAD'), head)
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), before.branch)
      assert.notInclude(git(working, 'worktree', 'list', '--porcelain'), before.path.replaceAll('\\', '/'))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live.skipIf(process.platform === 'win32')(
    'keeps what is written in a worktree as its task moves to Local, where it was written',
    () => {
      const { working, github } = onGitHub()
      return Effect.gen(function* () {
        const task = yield* opened(working)
        const before = yield* changeOf(task.taskId, null)
        writeFileSync(join(before.path, 'pay.md'), 'pay\n')
        git(before.path, 'add', 'pay.md')
        git(before.path, ...as, 'commit', '-q', '-m', 'Pay')
        // Written as the checkout takes the branch, after what the worktree held was committed.
        writeFileSync(join(working, '.git', 'info', 'attributes'), 'pay.md filter=late\n')
        git(working, 'config', 'filter.late.smudge', `echo late > '${before.path}/late.md'; cat`)
        assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
        assert.strictEqual((yield* changeOf(task.taskId, null)).kind, 'checkout')
        assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), before.branch)
        assert.strictEqual(readFileSync(join(before.path, 'late.md'), 'utf8'), 'late\n')
        const stays = (yield* notices(task.threadId)).find((one) => one.title.endsWith('its worktree stays'))
        assert.include(stays?.description ?? '', 'late.md has uncommitted changes there.')
      }).pipe(Effect.provide(runtimeWith(github)))
    },
  )

  it.live('moves one change at a time, refuses to drop it while it is Local, and frees a checkout moved on meanwhile', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Docs' })
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      const first = yield* changeOf(task.taskId, null)
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), first.branch)
      // Asked again, it is there already.
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      assert.strictEqual(
        yield* callTool(task.lead, 'remove_part', { part: 'folder', name: first.branch, why: 'Not needed.' }),
        'the task’s first change works Local: move it to a worktree first.',
      )
      // The person moved their checkout on meanwhile: the branch is free, and a worktree takes it.
      git(working, 'switch', '-q', 'main')
      assert.deepStrictEqual(yield* move(task.taskId, 'worktree'), { kind: 'moved' })
      const back = yield* changeOf(task.taskId, null)
      assert.strictEqual(back.kind, null)
      assert.strictEqual(git(back.path, 'rev-parse', '--abbrev-ref', 'HEAD'), first.branch)
      const said = (yield* notices(task.threadId)).findLast((one) => one.title.endsWith(': carries on in a worktree'))
      assert.strictEqual(said?.description, `On ${first.branch}.`)
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), 'main')
      // Local again, another change waits for it: one change at a time works Local.
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout', 'Docs'), {
        kind: 'waits',
        why: 'Another change of this task works Local: one change at a time can.',
      })
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), first.branch)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('moves a change start_change made to Local, and back, as it does the task’s first', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Docs' })
      const docs = yield* changeOf(task.taskId, 'Docs')
      // A worktree as the task's first is: moved, the checkout is on its branch and its folder has gone.
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout', 'Docs'), { kind: 'moved' })
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), docs.branch)
      assert.strictEqual((yield* changeOf(task.taskId, 'Docs')).kind, 'checkout')
      assert.isFalse(existsSync(docs.path))
      assert.deepStrictEqual(yield* move(task.taskId, 'worktree', 'Docs'), { kind: 'moved' })
      const back = yield* changeOf(task.taskId, 'Docs')
      assert.strictEqual(back.kind, null)
      assert.strictEqual(git(back.path, 'rev-parse', '--abbrev-ref', 'HEAD'), docs.branch)
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), 'main')
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a move held by the person’s checkout', () => {
  it.live('says once why it waits while that holds, again when the reason changes, and calls nothing off when nothing waits', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const runs = yield* Runs
      // Nothing waits: nothing to call off.
      yield* runs.dropMove({ envelope: yield* Runtime.envelope('task.drop_move', { taskId: task.taskId }), taskId: task.taskId })
      assert.lengthOf(yield* waitsKept(task.taskId), 0)
      // The person's two files, staged: changes git tracks. Untracked, they would hold nothing (DEV-322).
      writeFileSync(join(working, 'Board.tsx'), 'export {}\n')
      writeFileSync(join(working, 'Lane.tsx'), 'export {}\n')
      git(working, 'add', 'Board.tsx', 'Lane.tsx')
      const both = `Moves to Local once Board.tsx and Lane.tsx are committed in ${basename(working)}’s checkout.`
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'waits', why: both })
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'waits', why: both })
      assert.lengthOf(
        (yield* notices(task.threadId)).filter((one) => one.title === both),
        1,
      )
      assert.deepStrictEqual(
        (yield* waitsKept(task.taskId)).map((one) => one.why),
        [both],
      )
      // One committed, it waits for the other, and says so.
      git(working, ...as, 'commit', '-q', '-m', 'Board', '--', 'Board.tsx')
      const one = `Moves to Local once Lane.tsx is committed in ${basename(working)}’s checkout.`
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'waits', why: one })
      yield* until(notices(task.threadId), (said) => said.some((line) => line.title === one))
      // Both committed, it moves by itself.
      git(working, ...as, 'commit', '-q', '-m', 'Lane')
      const moved = yield* until(changeOf(task.taskId, null), (now) => now.kind === 'checkout')
      assert.isNull(moved.movingTo)
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), moved.branch)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a checkout with files git doesn’t track (DEV-322)', () => {
  it.live('moves to Local over them, and where git won’t, waits as it was, its worktree kept, said in words', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      // The task's branch has a Board.tsx, a docs folder and a file foo; the person keeps an untracked note beside each in turn
      // of their own that git won't switch over: a Board.tsx, a file docs, a folder foo.
      const worktree = (yield* changeOf(task.taskId, null)).path
      writeFileSync(join(worktree, 'Board.tsx'), 'export const board = 1\n')
      mkdirSync(join(worktree, 'docs'))
      writeFileSync(join(worktree, 'docs', 'a.md'), '# A\n')
      writeFileSync(join(worktree, 'foo'), 'foo\n')
      git(worktree, 'add', '.')
      git(worktree, ...as, 'commit', '-q', '-m', 'Board, docs and foo')
      writeFileSync(join(working, 'notes.txt'), 'mine\n')
      for (const [make, over] of [
        [() => writeFileSync(join(working, 'Board.tsx'), '// mine\n'), 'Board.tsx'],
        [() => writeFileSync(join(working, 'docs'), 'mine\n'), 'docs'],
        [
          () => {
            mkdirSync(join(working, 'foo'))
            writeFileSync(join(working, 'foo', 'bar'), 'mine\n')
          },
          'foo/',
        ],
      ] as const) {
        make()
        const why = `Moves to Local once ${over}, which git doesn’t track in ${basename(working)}’s checkout, is moved or removed.`
        assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'waits', why })
        // Nothing half-moved: the checkout is where it was, and the task's worktree is still its folder, on its branch.
        const still = yield* changeOf(task.taskId, null)
        assert.deepInclude(still, { kind: null, path: worktree, movingTo: 'checkout' })
        assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), 'main')
        assert.strictEqual(git(worktree, 'rev-parse', '--abbrev-ref', 'HEAD'), still.branch)
        assert.strictEqual(git(worktree, 'status', '--porcelain'), '')
        rmSync(join(working, over), { recursive: true })
      }
      // Moved aside, it moves; the note, in nothing's way, stays as it was.
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      const local = yield* changeOf(task.taskId, null)
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), local.branch)
      assert.isFalse(existsSync(worktree))
      assert.strictEqual(readFileSync(join(working, 'notes.txt'), 'utf8'), 'mine\n')
      assert.strictEqual(git(working, 'status', '--porcelain'), '?? notes.txt')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('takes to a worktree what the task made in the checkout and didn’t commit, never the person’s untracked files', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      writeFileSync(join(working, 'notes.txt'), 'mine\n')
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      const local = yield* changeOf(task.taskId, null)
      // Made while it worked there, and never committed.
      mkdirSync(join(working, 'src'))
      writeFileSync(join(working, 'src', 'new.ts'), 'export {}\n')
      assert.deepStrictEqual(yield* move(task.taskId, 'worktree'), { kind: 'moved' })
      const away = yield* changeOf(task.taskId, null)
      assert.strictEqual(away.kind, null)
      // Committed on its branch, and in its worktree; the checkout is back on main with only the person's note.
      assert.strictEqual(git(away.path, 'log', '-1', '--format=%s'), 'Work in progress, as the task moved to a worktree')
      assert.strictEqual(git(away.path, 'ls-files', 'src'), 'src/new.ts')
      assert.strictEqual(git(away.path, 'status', '--porcelain'), '')
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), 'main')
      assert.isFalse(existsSync(join(working, 'src', 'new.ts')))
      assert.strictEqual(git(working, 'status', '--porcelain'), '?? notes.txt')
      const said = (yield* notices(task.threadId)).findLast((one) => one.title.endsWith(': carries on in a worktree'))
      assert.strictEqual(
        said?.description,
        `On ${local.branch}; your checkout is back on main. src/new.ts, which it made in your checkout and hadn’t committed, is committed on ${local.branch} and came with it.`,
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('waits to move to a worktree where git won’t give the checkout back over a folder of the person’s, said in words', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      // The person's untracked foo/bar was there as the task took the checkout; main has since gained a file foo.
      git(working, 'switch', '-q', '-c', 'with-foo')
      writeFileSync(join(working, 'foo'), 'foo\n')
      git(working, 'add', 'foo')
      git(working, ...as, 'commit', '-q', '-m', 'Foo')
      git(working, 'switch', '-q', 'main')
      mkdirSync(join(working, 'foo'))
      writeFileSync(join(working, 'foo', 'bar'), 'mine\n')
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      git(working, 'branch', '-f', 'main', 'with-foo')
      const why = 'Moves to a worktree once foo/, which git doesn’t track, is moved or removed.'
      assert.deepStrictEqual(yield* move(task.taskId, 'worktree'), { kind: 'waits', why })
      const local = yield* changeOf(task.taskId, null)
      assert.deepInclude(local, { kind: 'checkout', movingTo: 'worktree' })
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), local.branch)
      assert.strictEqual(readFileSync(join(working, 'foo', 'bar'), 'utf8'), 'mine\n')
      // Moved aside, it moves.
      rmSync(join(working, 'foo'), { recursive: true })
      assert.deepStrictEqual(yield* move(task.taskId, 'worktree'), { kind: 'moved' })
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), 'main')
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a checkout another task holds', () => {
  it.live('holds a move to Local until that task is done with it, said in words', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      // Another task of the project's, planned and run the same way, works Local first.
      const coordinator = yield* Coordinator
      const body = 'Add a cache. [coordinator:plan] [coordinator:plan-no-review] [lead:finish] [lead:edit]'
      yield* coordinator.say({
        envelope: yield* Runtime.envelope('thread.send', { body }),
        threadId: yield* coordinator.thread(task.projectId),
        body,
        disposition: 'after_current',
      })
      const all = yield* until(
        cards(task.projectId),
        (found) => found.length === 2 && found.every((card) => card.phase === 'ready' && card.change !== null),
      )
      const other = all.find((card) => card.taskId !== task.taskId) ?? assert.fail('no other task')
      yield* until(
        Effect.flatMap(Sessions, (sessions) => sessions.busy(other.threadId)),
        (busy) => !busy,
      )
      assert.deepStrictEqual(yield* move(other.taskId, 'checkout'), { kind: 'moved' })
      const held = yield* move(task.taskId, 'checkout')
      assert.deepStrictEqual(held, {
        kind: 'waits',
        why: `Moves to Local once “${other.title}” is done with ${basename(working)}’s checkout.`,
      })
      assert.strictEqual((yield* changeOf(task.taskId, null)).movingTo, 'checkout')
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), (yield* changeOf(other.taskId, null)).branch)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a task Local from a detached checkout', () => {
  it.live('goes back to the commit the checkout was on, and its worktree can’t be removed while there', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      git(working, 'switch', '-q', '--detach')
      const was = git(working, 'rev-parse', 'HEAD')
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      const local = yield* changeOf(task.taskId, null)
      assert.strictEqual(local.returnsTo, was)
      const said = (yield* notices(task.threadId)).findLast((one) => one.title.endsWith(`: checked out ${local.branch}`))
      assert.strictEqual(said?.description, `It was on ${was.slice(0, 7)}, and goes back when you settle this task.`)
      assert.strictEqual(
        yield* callTool(task.lead, 'remove_part', { part: 'folder', why: 'Only reading now.' }),
        'The task works Local: move it to a worktree first.',
      )
      // The person's two files, staged, hold it there.
      writeFileSync(join(working, 'Board.tsx'), 'export {}\n')
      writeFileSync(join(working, 'Lane.tsx'), 'export {}\n')
      git(working, 'add', 'Board.tsx', 'Lane.tsx')
      assert.deepStrictEqual(yield* move(task.taskId, 'worktree'), {
        kind: 'waits',
        why: 'Moves to a worktree once Board.tsx and Lane.tsx are committed.',
      })
      git(working, 'add', '-A')
      git(working, ...as, 'commit', '-q', '-m', 'Board and lane')
      // Committed, it moves by itself; the checkout goes back to the commit it was on.
      yield* until(changeOf(task.taskId, null), (now) => now.kind === null)
      assert.strictEqual(git(working, 'rev-parse', 'HEAD'), was)
      assert.strictEqual(git(working, 'rev-parse', '--abbrev-ref', 'HEAD'), 'HEAD')
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})
