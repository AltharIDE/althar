import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { checksWentOf, type Heard, heardOf } from '../../../src/read/queries/checksWent'
import { Queries } from '../../../src/read/queries/queries'
import { Sessions } from '../../../src/sessions/sessions'
import { addItem } from '../../../src/store/threads/threads'
import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { repository, runtime } from '../../support/support'

/*
 * How a pull request went, on its Change card (DEV-200): its checks passed on the push that opened it, on every push since,
 * or after so many fixes, a fix being a push after its checks failed, a reviewer on its host asked for changes, or its lead
 * was asked for changes, by the person or a review step's findings; said only while its checks pass on its head.
 */

/** Each heard a minute after the last, in the order given. */
const inOrder = (...heard: ReadonlyArray<(at: string) => Heard>) => heard.map((one, i) => one(minute(i)))
const minute = (i: number) => `2026-11-02T09:${String(10 + i).padStart(2, '0')}:00.000Z`
const passed = (sha: string) => (at: string) => ({ kind: 'checks', sha, at, outcome: 'passed', failed: 0 }) as const
const failed =
  (sha: string, n = 1) =>
  (at: string) =>
    ({ kind: 'checks', sha, at, outcome: 'failed', failed: n }) as const
/** Failed only as cancelled checks did, which say nothing of the change. */
const cancelled = (sha: string) => (at: string) => ({ kind: 'checks', sha, at, outcome: 'failed', failed: 0 }) as const
/** Pushed, or its checks seen running. */
const seen = (sha: string) => (at: string) => ({ kind: 'seen', sha, at }) as const
const review =
  (sha: string, verdict: string, author = 'ana') =>
  (at: string) =>
    ({ kind: 'review', sha, at, author, verdict }) as const

describe('how a pull request went', () => {
  it('passed on the push that opened it', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(passed('a')), [], 'a'), { pushes: 1, fixes: 0 })
    assert.deepStrictEqual(checksWentOf(inOrder(seen('a'), passed('a')), [], 'a'), { pushes: 1, fixes: 0 })
  })

  it('passed after a fix, and after several', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(failed('a'), passed('b')), [], 'b'), { pushes: 2, fixes: 1 })
    assert.deepStrictEqual(checksWentOf(inOrder(failed('a'), failed('b', 2), failed('c'), passed('d')), [], 'd'), { pushes: 4, fixes: 3 })
  })

  it('passed on every push, none of them sent back', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(passed('a'), passed('b'), passed('c')), [], 'c'), { pushes: 3, fixes: 0 })
  })

  it('counts a push whose checks never finished, pushed over while they ran: the one that passed wasn’t its first', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(seen('a'), seen('b'), passed('b')), [], 'b'), { pushes: 2, fixes: 0 })
    // Or whose only failures were cancelled checks: pushed, but nothing sent it back.
    assert.deepStrictEqual(checksWentOf(inOrder(cancelled('a'), passed('b')), [], 'b'), { pushes: 2, fixes: 0 })
    assert.deepStrictEqual(checksWentOf(inOrder(cancelled('a'), passed('a')), [], 'a'), { pushes: 1, fixes: 0 })
  })

  it('counts a failure after it had passed, as a later push broke it and another fixed it', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(passed('a'), failed('b'), passed('c')), [], 'c'), { pushes: 3, fixes: 1 })
  })

  it('counts no fix for a failure that passed when run again on the same commit', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(failed('a'), passed('a')), [], 'a'), { pushes: 1, fixes: 0 })
    assert.deepStrictEqual(checksWentOf(inOrder(failed('a'), failed('a'), passed('a'), passed('b')), [], 'b'), { pushes: 2, fixes: 0 })
  })

  it('counts a fix for each push after a reviewer on its host asked for changes', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(passed('a'), review('a', 'changes_requested'), passed('b')), [], 'b'), {
      pushes: 2,
      fixes: 1,
    })
    assert.deepStrictEqual(
      checksWentOf(
        inOrder(passed('a'), review('a', 'changes_requested'), passed('b'), review('b', 'changes_requested', 'ben'), passed('c')),
        [],
        'c',
      ),
      { pushes: 3, fixes: 2 },
    )
  })

  it('counts no fix for a review that only commented, or approved after asking on the same head', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(passed('a'), review('a', 'commented'), passed('b')), [], 'b'), { pushes: 2, fixes: 0 })
    assert.deepStrictEqual(
      checksWentOf(inOrder(passed('a'), review('a', 'changes_requested'), review('a', 'approved'), passed('b')), [], 'b'),
      { pushes: 2, fixes: 0 },
    )
    // Another reviewer's approval answers nothing of theirs.
    assert.deepStrictEqual(
      checksWentOf(inOrder(passed('a'), review('a', 'changes_requested'), review('a', 'approved', 'ben'), passed('b')), [], 'b'),
      { pushes: 2, fixes: 1 },
    )
  })

  it('counts a fix for each push after the person asked its lead for changes, on the head that stood then', () => {
    const heard = inOrder(seen('a'), passed('a'), seen('b'), passed('b'), seen('c'), passed('c'))
    // Asked while a stood, then while b did: c answered the second.
    assert.deepStrictEqual(checksWentOf(heard, [minute(1), minute(3)], 'c'), { pushes: 3, fixes: 2 })
    // Asked twice of a, which one push answered: one fix.
    assert.deepStrictEqual(checksWentOf(heard, ['2026-11-02T09:11:10.000Z', '2026-11-02T09:11:20.000Z'], 'c'), { pushes: 3, fixes: 1 })
    // Asked before Althar saw the head that opened it: of that one.
    assert.deepStrictEqual(checksWentOf(heard, ['2026-11-02T09:05:00.000Z'], 'c'), { pushes: 3, fixes: 1 })
  })

  it('counts one fix for a push that answered a failure and an ask for changes on the same head', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(failed('a'), review('a', 'changes_requested'), passed('b')), [minute(0)], 'b'), {
      pushes: 2,
      fixes: 1,
    })
  })

  it('counts no fix yet for an ask on its head that no push has answered', () => {
    assert.deepStrictEqual(checksWentOf(inOrder(passed('a'), review('a', 'changes_requested')), [minute(1)], 'a'), { pushes: 1, fixes: 0 })
  })

  it('says nothing while its checks fail on its head, or ran again there and failed', () => {
    assert.isUndefined(checksWentOf(inOrder(failed('a')), [], 'a'))
    assert.isUndefined(checksWentOf(inOrder(passed('a'), failed('b')), [], 'b'))
    assert.isUndefined(checksWentOf(inOrder(passed('a'), failed('a')), [], 'a'))
    assert.isUndefined(checksWentOf(inOrder(cancelled('a')), [], 'a'))
  })

  it('says nothing while its head’s checks haven’t finished, nor of one that never had any', () => {
    // Pushed over after its checks passed, the new head's still run: how they end isn't heard yet.
    assert.isUndefined(checksWentOf(inOrder(passed('a'), seen('b')), [], 'b'))
    assert.isUndefined(checksWentOf([], [], 'a'))
    assert.isUndefined(checksWentOf(inOrder(passed('a')), [], null))
  })

  it('reads what each observation keeps, checks kept before they counted their failures as failed', () => {
    const at = minute(0)
    assert.deepStrictEqual(
      heardOf('checks', JSON.stringify({ sha: 'a', outcome: 'passed', failed: 0, id: 'checks:a:passed:1' }), at),
      passed('a')(at),
    )
    assert.deepStrictEqual(heardOf('checks', JSON.stringify({ sha: 'a', outcome: 'failed' }), at), failed('a')(at))
    assert.deepStrictEqual(heardOf('checks', JSON.stringify({ sha: 'a', outcome: 'running' }), at), seen('a')(at))
    assert.deepStrictEqual(heardOf('pushed', JSON.stringify({ sha: 'a' }), at), seen('a')(at))
    assert.deepStrictEqual(heardOf('checks_running', JSON.stringify({ sha: 'a' }), at), seen('a')(at))
    assert.deepStrictEqual(
      heardOf('review', JSON.stringify({ author: 'ana', verdict: 'changes_requested', sha: 'a' }), at),
      review('a', 'changes_requested')(at),
    )
    assert.isUndefined(heardOf('review', JSON.stringify({ author: 'ana', verdict: 'approved', sha: null }), at))
    assert.isUndefined(heardOf('checks', '{', at))
    assert.isUndefined(heardOf('comment', JSON.stringify({ author: 'ana' }), at))
  })
})

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:')))

describe('a task’s thread', () => {
  it.live('gives each pull request Althar opened how it went, and none to one it was attached to', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const sessions = yield* Sessions
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      /**
       * A pull request of a task of its own, opened at 09:00 and now at `head`, with what its link kept a minute apart from
       * 09:10, as listening keeps it, and what was said to its lead when.
       */
      const task = (
        number: number,
        head: string,
        kept: ReadonlyArray<readonly [kind: string, payload: object]>,
        more: {
          readonly snapshot?: object
          readonly said?: ReadonlyArray<{ readonly at: string; readonly by: 'window' | 'internal' }>
          readonly reviewed?: ReadonlyArray<{ readonly at: string; readonly verdict: string; readonly afterMerge?: boolean }>
        } = {},
      ) =>
        Effect.gen(function* () {
          const made = yield* projects.createTask({
            envelope: yield* Runtime.envelope('task.create', {}),
            projectId: opened.projectId,
            title: `Task ${number}`,
            draft: true,
          })
          const linkId = yield* newId(Ids.externalLink)
          const url = `https://github.com/meridian/api/pull/${number}`
          const at = '2026-11-02T09:00:00.000Z'
          yield* sql`INSERT INTO external_links ${sql.insert({
            id: linkId,
            projectId: opened.projectId,
            taskId: made.taskId,
            product: 'github',
            kind: 'change',
            externalId: String(number),
            ref: String(number),
            key: `#${number}`,
            url,
            ...snapshotColumns({
              number,
              title: `Task ${number}`,
              url,
              state: 'open',
              draft: false,
              headSha: head,
              checks: { sha: head, outcome: 'passed', passed: 1, failed: 0, running: 0, total: 1, failing: [] },
              words: { noun: 'pull request', short: 'PR', prefix: '#' },
              repository: ['meridian', 'api'],
              ...more.snapshot,
            }),
            listening: 1,
            createdAt: at,
            updatedAt: at,
          })}`
          for (const [i, [kind, payload]] of kept.entries())
            yield* sql`INSERT INTO observations ${sql.insert({
              id: yield* newId(Ids.observation),
              projectId: opened.projectId,
              subjectType: 'external_link',
              subjectId: linkId,
              kind,
              payload: JSON.stringify(payload),
              source: 'github',
              observedAt: minute(i),
            })}`
          for (const one of more.said ?? []) {
            const { inputId } = yield* sessions.send({
              envelope: yield* Runtime.envelope('thread.send', { threadId: made.threadId, body: 'Name it better.' }),
              threadId: made.threadId,
              body: 'Name it better.',
              sender: { kind: one.by },
            })
            yield* sql`UPDATE user_inputs SET accepted_at = ${one.at} WHERE id = ${inputId}`
          }
          for (const one of more.reviewed ?? []) {
            const itemId = yield* addItem({ projectId: opened.projectId as ProjectId, threadId: made.threadId }, 'step_result', {
              step: 'review',
              round: 1,
              summary: 'Reviewed.',
              verdict: one.verdict,
              findings: one.verdict === 'pass' ? [] : [{ severity: 'major', title: 'The limit is off by one', where: 'src/limit.ts:12' }],
              ...(one.afterMerge === true ? { afterMerge: { url: `https://github.com/meridian/api/pull/${number}` } } : {}),
            })
            yield* sql`UPDATE thread_items SET created_at = ${one.at} WHERE id = ${itemId}`
          }
          const { task: shown } = yield* queries.thread(made.threadId, { limit: 0 })
          return shown.changes[0]?.checksWent
        })
      const checks = (sha: string, outcome: string, failed = 0) =>
        ['checks', { sha, outcome, failed, id: `checks:${sha}:${outcome}:1` }] as const
      assert.deepStrictEqual(yield* task(1, 'b', [checks('a', 'failed', 1), ['pushed', { sha: 'b' }], checks('b', 'passed')]), {
        pushes: 2,
        fixes: 1,
      })
      assert.deepStrictEqual(yield* task(2, 'a', [checks('a', 'passed')]), { pushes: 1, fixes: 0 })
      // Pushed over while its checks ran: the head that passed was its second push.
      assert.deepStrictEqual(
        yield* task(3, 'b', [['checks_running', { sha: 'a' }], ['checks_running', { sha: 'b' }], checks('b', 'passed')]),
        {
          pushes: 2,
          fixes: 0,
        },
      )
      // A reviewer on its host asked for changes on the second; the person asked for more on the third, from their window.
      // What they said before it opened, and Althar's own words to its lead, asked nothing of the first.
      assert.deepStrictEqual(
        yield* task(
          4,
          'd',
          [
            checks('a', 'passed'),
            ['pushed', { sha: 'b' }],
            checks('b', 'passed'),
            ['review', { author: 'ana', verdict: 'changes_requested', sha: 'b' }],
            ['pushed', { sha: 'c' }],
            checks('c', 'passed'),
            ['pushed', { sha: 'd' }],
            checks('d', 'passed'),
          ],
          {
            said: [
              { at: '2026-11-02T08:30:00.000Z', by: 'window' },
              { at: '2026-11-02T09:10:30.000Z', by: 'internal' },
              { at: minute(5), by: 'window' },
            ],
          },
        ),
        { pushes: 4, fixes: 2 },
      )
      // A review step of Althar's found something on the first, for its lead to settle; one that passed, or read it after a
      // merge, asked nothing of the second.
      assert.deepStrictEqual(
        yield* task(
          5,
          'c',
          [checks('a', 'passed'), ['pushed', { sha: 'b' }], checks('b', 'passed'), ['pushed', { sha: 'c' }], checks('c', 'passed')],
          {
            reviewed: [
              { at: '2026-11-02T09:10:30.000Z', verdict: 'changes_requested' },
              { at: '2026-11-02T09:12:30.000Z', verdict: 'pass' },
              { at: '2026-11-02T09:12:40.000Z', verdict: 'changes_requested', afterMerge: true },
            ],
          },
        ),
        { pushes: 3, fixes: 1 },
      )
      // Attached, Althar didn't see the push that opened it.
      assert.isUndefined(yield* task(6, 'a', [checks('a', 'passed')], { snapshot: { attached: true } }))
      // No checks heard: nothing to say.
      assert.isUndefined(yield* task(7, 'a', []))
    }).pipe(Effect.provide(withQueries())),
  )
})
