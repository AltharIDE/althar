import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { played, script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import * as Runtime from '../../../src/runtime'
import { changedLine, changedWhileAway, foldSeen, markSeen, NAMED } from '../../../src/sessions/turns/whileAway'
import { Projects } from '../../../src/workspace/projects/projects'
import { commandId, served, windowClient } from '../../support/socket'
import { repository, runtime, task as madeTask, until } from '../../support/support'

/*
 * A lead is told which files changed in its folder since its last turn ended, that it didn't change (DEV-354,
 * docs/decisions/agents.md, "What changed while it was away"): first in its next turn, named, a long list cut to a few and
 * a count, and nothing where nothing changed. What it changed itself, and what Althar committed as itself, aren't named.
 */

const SAID = 'Changed in your folder since your last turn:'
const opened = Effect.gen(function* () {
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return project.projectId as ProjectId
})
const commitAs = (cwd: string, who: { readonly name: string; readonly email: string }, file: string, text: string) => {
  writeFileSync(join(cwd, file), text)
  execFileSync('git', ['add', file], { cwd })
  execFileSync('git', ['-c', `user.name=${who.name}`, '-c', `user.email=${who.email}`, 'commit', '-q', '-m', `Change ${file}`], { cwd })
}

describe('a lead, as files change in its folder between its turns', () => {
  it.live('is told the ones it didn’t change first in its next turn, and nothing where nothing changed', () => {
    const agent = script({
      lead: [
        // Its brief, alone.
        [],
        // Its own work in a turn is never news to it.
        [
          { commit: 'notes.txt', message: 'Add notes' },
          { commit: 'todo.txt', message: 'Add a list of what is left' },
        ],
        [],
        [],
        [],
      ],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const projectId = yield* opened
        const window = yield* windowClient
        const sql = yield* SqlClient.SqlClient
        const task = yield* window.CreateTask({ commandId: commandId(), projectId, title: 'Fix the VAT rounding' })
        yield* window.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'claude-code' })
        yield* until(sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${task.threadId}`, (rows) =>
          rows.some((row) => row.state === 'completed'),
        )
        const sent = (body: string) =>
          Effect.gen(function* () {
            yield* window.Send({ commandId: commandId(), threadId: task.threadId, body, disposition: 'after_current' })
            const [turn] = yield* until(
              sql<{ prompt: string; state: string }>`
                SELECT d.prompt, d.state FROM turn_deliveries d JOIN turn_delivery_inputs i ON i.delivery_id = d.id
                JOIN user_inputs u ON u.id = i.user_input_id WHERE u.thread_id = ${task.threadId} AND u.body = ${body}`,
              (rows) => rows[0]?.state === 'completed',
            )
            return turn?.prompt ?? ''
          })
        assert.notInclude(yield* sent('Round VAT per line.'), SAID)
        const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.id} AND access = 'write'`
        const cwd = folder?.path ?? assert.fail('no worktree')
        assert.isTrue(existsSync(join(cwd, 'todo.txt')))

        // Edited while it was away: a file changed, one added in a folder, one deleted, one committed by hand. Althar's own
        // commit, as a merge of the base it brings in, and its own folder aren't the lead's to read again.
        mkdirSync(join(cwd, 'src'), { recursive: true })
        writeFileSync(join(cwd, 'src', 'vat.ts'), 'export const vat = (net: number) => Math.round(net * 27) / 100\n')
        writeFileSync(join(cwd, 'notes.txt'), 'Rounded per line, as the accountant asked.\n')
        rmSync(join(cwd, 'README.md'))
        commitAs(cwd, { name: 'The person', email: 'person@example.com' }, 'CHANGELOG.md', 'Rounding per line.\n')
        commitAs(cwd, { name: 'Althar', email: 'althar@localhost' }, 'BASE.md', 'From main.\n')
        mkdirSync(join(cwd, '.althar'), { recursive: true })
        writeFileSync(join(cwd, '.althar', 'scratch.md'), 'Althar’s own.\n')
        const next = yield* sent('And the totals?')
        assert.include(
          next,
          "Changed in your folder since your last turn: `CHANGELOG.md`, `README.md` (deleted), `notes.txt`, `src/vat.ts`. You didn't make these changes. Read them again before you edit them, and keep them unless asked otherwise.",
        )
        assert.notInclude(next, 'todo.txt')
        assert.notInclude(next, 'BASE.md')
        assert.notInclude(next, '.althar')

        // Told once: the turn after says nothing, as nothing changed since.
        assert.notInclude(yield* sent('Thanks.'), SAID)

        // One file is said as one.
        writeFileSync(join(cwd, 'src', 'vat.ts'), 'export const vat = (net: number) => Math.round(net * 0.27 * 100) / 100\n')
        assert.include(
          yield* sent('One more look?'),
          "Changed in your folder since your last turn: `src/vat.ts`. You didn't make this change. Read it again before you edit it, and keep it unless asked otherwise.",
        )
        played(agent)
      }),
    ).pipe(Effect.provide(served(runtime(':memory:', { script: agent }))))
  })

  it.effect('isn’t told what a Take back put back, and is told the rest', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task } = yield* madeTask()
      const [folder] = yield* sql<{
        id: string
        path: string
      }>`SELECT id, path FROM folders WHERE task_id = ${task.taskId} AND access = 'write'`
      const cwd = folder?.path ?? assert.fail('no worktree')
      // Never seen, as before its first turn ended: nothing to say.
      writeFileSync(join(cwd, 'early.txt'), 'Before its first turn.\n')
      assert.deepStrictEqual(yield* changedWhileAway(task.threadId, cwd), [])
      yield* markSeen(task.threadId)
      writeFileSync(join(cwd, 'mine.txt'), 'The person’s.\n')
      writeFileSync(join(cwd, 'README.md'), 'As a Take back put it back.\n')
      yield* foldSeen(task.threadId, folder?.id ?? '', cwd, ['README.md'])
      assert.deepStrictEqual(yield* changedWhileAway(task.threadId, cwd), [{ path: 'mine.txt', deleted: false }])
    }).pipe(Effect.provide(runtime())),
  )

  it('names a few files of a long list, and counts the rest', () => {
    const many = Array.from({ length: NAMED + 7 }, (_, n) => ({ path: `src/file${n}.ts`, deleted: false }))
    const line = changedLine(many) ?? assert.fail('nothing said')
    assert.include(line, `\`src/file${NAMED - 1}.ts\` and 7 more files.`)
    assert.notInclude(line, `src/file${NAMED}.ts`)
    assert.include(changedLine(many.slice(0, NAMED + 1)) ?? '', 'and 1 more file.')
    assert.isNull(changedLine([]))
  })
})
