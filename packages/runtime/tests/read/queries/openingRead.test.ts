import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { CardObject, FeedObject } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { vi } from 'vitest'

import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Setups } from '../../../src/workspace/launches/setups'
import { Projects } from '../../../src/workspace/projects/projects'
import { repository, runtime, settle, until } from '../../support/support'

/*
 * A window opens on its project's cards (`queries.collections`), and each card's git took up to a second in a large
 * repository, so a project of thirty tasks opened half a minute late. The opening read asks git nothing: it shows each
 * card as it was last written, or from the record where that can't be shown, and the watcher looks at each again after, a
 * few at a time, and says what git changed.
 */

/** Git, held: each command in one of these folders is counted, and starts only once it is let go. */
const git = vi.hoisted(() => {
  let letGo = () => {}
  return {
    folders: [] as Array<string>,
    asked: [] as Array<string>,
    gate: Promise.resolve(),
    hold(folders: Array<string>) {
      this.folders = folders
      this.gate = new Promise((resolve) => {
        letGo = resolve
      })
    },
    release: () => letGo(),
  }
})
vi.mock('../../../src/kit/machine/spawner', async (original) => {
  const actual = await original<typeof import('../../../src/kit/machine/spawner')>()
  return {
    ...actual,
    startApart: (...args: Parameters<typeof actual.startApart>): ReturnType<typeof actual.startApart> => {
      const [command] = args
      const said = [command.cwd, ...command.args].join(' ')
      const folder = command.command === 'git' ? git.folders.find((one) => said.includes(one)) : undefined
      if (folder === undefined) return actual.startApart(...args)
      git.asked.push(folder)
      let stopped = () => {}
      return {
        result: git.gate.then(() => {
          const started = actual.startApart(...args)
          stopped = started.stop
          return started.result
        }),
        stop: () => stopped(),
      }
    },
  }
})

const althar = (folder: string) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(join(folder, 'profile.sqlite'), {}, { keptFor: Duration.hours(1) })))

const isCard = (object: FeedObject): object is CardObject => object.kind === 'card'

/** A project's open cards as a window opens on them, by their task. */
const opened = (projectId: string) =>
  Effect.gen(function* () {
    const { collections } = yield* (yield* Queries).collections([{ key: { of: 'open', projectId } }])
    const [read] = collections
    if (read?._tag !== 'Range') return assert.fail(`not a range: ${JSON.stringify(read)}`)
    return new Map(read.members.filter(isCard).flatMap((card) => (card.id === projectId ? [] : [[card.id, card.task] as const])))
  })

describe('the read a window opens on', () => {
  it.live('asks git nothing, shows every card at once, and has what git changed after', () => {
    const folder = mkdtempSync(join(tmpdir(), 'althar-opening-read-'))
    return Effect.gen(function* () {
      const { projectId, built, plain, folders } = yield* Effect.gen(function* () {
        const projects = yield* Projects
        const plans = yield* Plans
        const setups = yield* Setups
        const actor = (yield* Instance).personId
        const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const { taskId: built } = yield* projects.createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId,
          title: 'Add a retry',
          description: '[lead:wait]',
          draft: true,
        })
        const planId = yield* plans.propose({
          projectId: projectId as ProjectId,
          taskId: built,
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          reason: null,
          actorId: actor,
        })
        yield* plans.start(planId, actor)
        const plain = yield* Effect.forEach(['Quiet', 'Moved', 'Never written', 'Written by another version', 'Folder gone'], (title) =>
          Effect.flatMap(Runtime.envelope('task.create', { title }), (envelope) =>
            projects.createTask({ envelope, projectId, title, plain: true }),
          ),
        )
        yield* Effect.forEach(plain, (one) => setups.ready(one.taskId))
        const sql = yield* SqlClient.SqlClient
        yield* until(
          sql<{ view: string }>`SELECT view FROM board_card_views`,
          (rows) => rows.length === 6 && rows.some((row) => row.view.includes('"changed":{"files":0')),
          'each card to be written',
        )
        yield* settle()
        const rows = yield* sql<{
          taskId: string
          path: string
        }>`SELECT task_id, path FROM folders WHERE state = 'ready' AND task_id IS NOT NULL`
        return { projectId, built, plain: plain.map((one) => one.taskId), folders: new Map(rows.map((row) => [row.taskId, row.path])) }
      }).pipe(Effect.provide(althar(folder)), Effect.scoped)
      const [quiet, moved, unwritten, other, gone] = plain as [string, string, string, string, string]
      assert.strictEqual(folders.size, 6)

      // Closed, and before it opens again: a commit by hand in one, one's folder removed, one never written, one written by a
      // version that kept its cards otherwise, and one that moved after the cards were last said to be up to date.
      const worktree = folders.get(built)!
      writeFileSync(join(worktree, 'retry.ts'), 'retry\n')
      const run = (...args: Array<string>) =>
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: worktree })
      run('add', '.')
      run('commit', '-q', '-m', 'Write retry.ts')
      rmSync(folders.get(gone)!, { recursive: true, force: true })
      const store = new DatabaseSync(join(folder, 'profile.sqlite'))
      const written = store.prepare('SELECT view FROM board_card_views WHERE task_id = ?').get(moved) as { view: string }
      const write = store.prepare('UPDATE board_card_views SET view = ? WHERE task_id = ?')
      write.run(written.view.replaceAll('Moved', 'As it was before'), moved)
      write.run(JSON.stringify([{ title: 'As another version wrote it' }]), other)
      store.prepare('DELETE FROM board_card_views WHERE task_id = ?').run(unwritten)
      const { cursor } = store.prepare('SELECT min(cursor) AS cursor FROM change_log_of WHERE task_id = ?').get(moved) as { cursor: number }
      store
        .prepare('INSERT INTO board_cards_as_of (one, cursor) VALUES (1, ?) ON CONFLICT (one) DO UPDATE SET cursor = excluded.cursor')
        .run(cursor - 1)
      store.close()

      git.hold([...folders.values()])
      yield* Effect.gen(function* () {
        const before = yield* (yield* Queries).cursor
        const cards = yield* opened(projectId)
        const titles = Object.fromEntries([...cards].map(([id, task]) => [id, task?.title]))
        assert.deepStrictEqual(titles, {
          [built]: 'Add a retry',
          [quiet]: 'Quiet',
          [moved]: 'Moved',
          [unwritten]: 'Never written',
          [other]: 'Written by another version',
          [gone]: 'Folder gone',
        })
        // Git answers nothing yet: read again and again, no card asks it of its folder but those the watcher looks at,
        // two at a time.
        const looked = Effect.sync(() => new Set(git.asked))
        yield* until(looked, (now) => now.size > 0, 'the watcher to look')
        for (let read = 0; read < 5; read += 1) {
          assert.strictEqual((yield* opened(projectId)).size, 6)
          const { items } = yield* (yield* Queries).coordinator(projectId)
          assert.isTrue(items.some((item) => item.kind === 'task'))
        }
        assert.isAtMost((yield* looked).size, 2, 'the read asks git nothing')
        // Git answers: what was committed meanwhile is said on the feed, and read.
        git.release()
        yield* until(
          (yield* Queries).changesSince(before, 1000),
          (changes) => changes.some((change) => change.aggregateType === 'card' && change.aggregateId === built),
          'the card to be said',
        )
        yield* until(opened(projectId), (now) => now.get(built)?.changed?.files === 1, 'its commit to be shown')
        assert.strictEqual((yield* opened(projectId)).size, 6)
      }).pipe(Effect.ensuring(Effect.sync(git.release)), Effect.provide(althar(folder)), Effect.scoped)
    }).pipe(Effect.ensuring(Effect.sync(() => removeTreeSync(folder))))
  })
})
