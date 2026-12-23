import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { played, script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit } from 'effect'
import { SqlClient } from 'effect/sql'

import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { changedLine, changedWhileAway, foldSeen, markSeen, NAMED } from '../../../src/sessions/turns/whileAway'
import { Projects } from '../../../src/workspace/projects/projects'
import { commandId, served, windowClient } from '../../support/socket'
import { repository, runtime, task as madeTask, turns, until } from '../../support/support'

/*
 * A lead is told which files changed in its folder since its last turn ended, that it didn't change (DEV-354,
 * docs/decisions/agents.md, "What changed while it was away"): first in its next turn, named, a long list cut to a few and
 * a count, and nothing where nothing changed. What it changed itself, and what Althar committed as itself, aren't named.
 */

const SAID = 'Changed in your folder since your last turn:'
const opened = Effect.gen(function* () {
  const projects = yield* Projects
  const root = repository()
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
  return { projectId: project.projectId as ProjectId, root }
})
const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd, encoding: 'utf8' }).trim()
const commitAs = (cwd: string, who: { readonly name: string; readonly email: string }, file: string, text: string) => {
  writeFileSync(join(cwd, file), text)
  git(cwd, 'add', file)
  git(cwd, '-c', `user.name=${who.name}`, '-c', `user.email=${who.email}`, 'commit', '-q', '-m', `Change ${file}`)
}
const PERSON = { name: 'The person', email: 'person@example.com' }

/** A merge Althar makes as itself of a base commit someone else wrote, as it brings a merged base into a stacked change. */
const altharMerges = (cwd: string, file: string) => {
  commitAs(cwd, { name: 'A colleague', email: 'colleague@example.com' }, file, 'From main.\n')
  const base = git(cwd, 'rev-parse', 'HEAD')
  git(cwd, 'reset', '-q', '--hard', 'HEAD~1')
  git(cwd, '-c', 'user.name=Althar', '-c', 'user.email=althar@localhost', 'merge', '-q', '--no-ff', '--no-edit', base)
}

describe('a lead, as files change in its folder between its turns', () => {
  for (const worksIn of ['worktree', 'checkout'] as const)
    it.live(`is told the ones it didn’t change first in its next turn, and nothing where nothing changed: in a ${worksIn}`, () => {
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
          // A fresh session on another agent: its brief alone, with nothing said to it.
          [],
        ],
      })
      return Effect.scoped(
        Effect.gen(function* () {
          const { projectId, root } = yield* opened
          const window = yield* windowClient
          const sql = yield* SqlClient.SqlClient
          const task = yield* window.CreateTask({ commandId: commandId(), projectId, title: 'Fix the VAT rounding' })
          // Local: the task works in the person's own checkout, where their edits are likeliest.
          if (worksIn === 'checkout') {
            const head = git(root, 'rev-parse', 'HEAD')
            const moved = yield* window.MoveTask({
              commandId: commandId(),
              taskId: task.id,
              to: 'checkout',
              change: null,
              consent: { branch: null, head },
            })
            assert.deepStrictEqual(moved, { kind: 'moved' })
          }
          const completed = (sessions: number) =>
            until(
              sql<{ prompt: string; state: string }>`
                SELECT d.prompt, d.state FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
                WHERE d.thread_id = ${task.threadId} AND s.id = (SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId}
                  ORDER BY started_at DESC, rowid DESC LIMIT 1)
                  AND (SELECT count(*) FROM provider_sessions WHERE thread_id = ${task.threadId}) = ${sessions}`,
              (rows) => rows[0]?.state === 'completed',
            )
          yield* window.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'claude-code' })
          yield* completed(1)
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
          const [folder] = yield* sql<{ path: string; kind: string | null }>`
            SELECT path, kind FROM folders WHERE task_id = ${task.id} AND access = 'write'`
          assert.strictEqual(folder?.kind ?? 'worktree', worksIn)
          const cwd = folder?.path ?? assert.fail('no folder')
          assert.isTrue(existsSync(join(cwd, 'todo.txt')))

          // Edited while it was away: a file changed, one added in a folder, one deleted, one committed by hand. A merge Althar
          // made of the base, of a colleague's commit, and Althar's own folder aren't the lead's to read again.
          altharMerges(cwd, 'BASE.md')
          mkdirSync(join(cwd, 'src'), { recursive: true })
          writeFileSync(join(cwd, 'src', 'vat.ts'), 'export const vat = (net: number) => Math.round(net * 27) / 100\n')
          writeFileSync(join(cwd, 'notes.txt'), 'Rounded per line, as the accountant asked.\n')
          rmSync(join(cwd, 'README.md'))
          commitAs(cwd, PERSON, 'CHANGELOG.md', 'Rounding per line.\n')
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

          // Handed to another agent with nothing said to it, its fresh session's brief alone is told, once.
          yield* window.StopSession({ commandId: commandId(), threadId: task.threadId })
          writeFileSync(join(cwd, 'src', 'rates.ts'), 'export const RATE = 27\n')
          yield* window.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
          const [fresh] = yield* completed(2)
          const told = fresh?.prompt ?? ''
          assert.include(told, `${SAID} \`src/rates.ts\`.`)
          assert.strictEqual(told.split(SAID).length, 2)
          played(agent)
        }),
      ).pipe(Effect.provide(served(runtime(':memory:', { script: agent }))))
    })

  it.live('is told after Althar restarts what changed while it was closed', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-away-')), 'althar.sqlite')
    const say = (threadId: string, body: string) =>
      Effect.gen(function* () {
        const sessions = yield* Sessions
        yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body }), threadId, body })
        const done = yield* until(turns(threadId), (rows) =>
          rows.some((row) => (row.prompt ?? '').endsWith(body) && row.state === 'completed'),
        )
        return done.find((row) => (row.prompt ?? '').endsWith(body))?.prompt ?? ''
      })
    return Effect.gen(function* () {
      // Its first launch: a turn ends, and what the lead saw is kept; then Althar quits.
      const first = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { task } = yield* madeTask()
        yield* (yield* Sessions).start({ threadId: task.threadId, agentId: 'codex' })
        yield* until(turns(task.threadId), (rows) => rows.length >= 1 && rows.every((row) => row.state === 'completed'))
        assert.notInclude(yield* say(task.threadId, 'Start with the totals.'), SAID)
        const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId} AND access = 'write'`
        return { threadId: task.threadId, cwd: folder?.path ?? '' }
      }).pipe(Effect.provide(runtime(file)))
      writeFileSync(join(first.cwd, 'README.md'), '# Meridian, edited while Althar was closed\n')
      // The next launch tells it, from what the first kept.
      const exit = yield* Effect.gen(function* () {
        yield* (yield* Sessions).start({ threadId: first.threadId, agentId: 'codex' })
        const prompt = yield* say(first.threadId, 'Carry on.')
        assert.include(prompt, `${SAID} \`README.md\`.`)
      }).pipe(Effect.provide(runtime(file)), Effect.exit)
      if (Exit.isFailure(exit)) return yield* Effect.die(Cause.squash(exit.cause))
    })
  })

  it.effect('isn’t told what a Take back put back, and is told the rest, beside a repository in Althar’s folder', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task } = yield* madeTask()
      const [folder] = yield* sql<{
        id: string
        path: string
      }>`SELECT id, path FROM folders WHERE task_id = ${task.taskId} AND access = 'write'`
      const cwd = folder?.path ?? assert.fail('no worktree')
      // A clone with nothing checked out in Althar's folder, which git can't stage, in a repository that doesn't ignore it.
      mkdirSync(join(cwd, '.althar', 'clone'), { recursive: true })
      git(join(cwd, '.althar', 'clone'), 'init', '-q')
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
