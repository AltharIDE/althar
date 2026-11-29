import type { ChangeRequest, CodeHost, ConnectorFailed, Repository } from '@althar/connectors'
import { ConnectorFailed as Failed } from '@althar/connectors'
import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { keepUpdate, leftByAlthar } from '../src/branchUpdates'
import { Projects } from '../src/Projects'
import { timestamp } from '../src/records'
import * as Runtime from '../src/Runtime'
import { repository, runtime } from './support'

/*
 * Althar's own updates of a pull request's branch, read back (branchUpdates.ts) where the merge line's and Ship's tests
 * don't go: a branch Althar never pushed, an update read back already, one its host can't answer for now and is asked
 * again, one its host says someone else made, an update from a head that isn't Althar's, and one kept with nowhere to
 * keep it.
 */

const URL = 'https://github.test/meridian/api/pull/7'

/** A project with a task's link to the pull request at URL, as Ship keeps one. */
const linked = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const task = yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', {}),
    projectId: project.projectId,
    title: 'Retry refunds',
    draft: true,
  })
  const id = yield* newId(Ids.externalLink)
  const at = yield* timestamp
  yield* sql`INSERT INTO external_links ${sql.insert({ id, projectId: project.projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: '7', ref: 'PR #7', key: '7', url: URL, snapshot: JSON.stringify({ state: 'open' }), listening: 1, createdAt: at, updatedAt: at })}`
  return { link: { id, projectId: project.projectId, product: 'github' }, projectId: project.projectId }
})

/** A host that answers `madeFrom` as the test says, counting how often it was asked; or one that can't tell at all. */
const hostThat = (
  answer?: (candidate: string | null, from: string, base: string | undefined) => Effect.Effect<boolean, ConnectorFailed>,
) => {
  const asked: Array<string> = []
  const host = (
    answer === undefined
      ? {}
      : {
          madeFrom: (_repository: Repository, change: ChangeRequest, from: string, base?: string) => {
            asked.push(`${from}->${change.headSha}${base === undefined ? '' : `@${base}`}`)
            return answer(change.headSha, from, base)
          },
        }
  ) as CodeHost
  return { host, asked }
}

const change = { number: 7, url: URL, headSha: 'unread' } as unknown as ChangeRequest
const repo = {} as Repository

const readBacks = (linkId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ payload: string }>`
      SELECT payload FROM observations WHERE subject_id = ${linkId} AND kind = 'branch_update_read' ORDER BY rowid`).map(
      (row) => (JSON.parse(row.payload) as { made: string | null }).made,
    )
  })

describe('reading back Althar’s updates of a branch', () => {
  it.effect('a branch Althar never pushed is no one’s of Althar’s; one still at its push is', () =>
    Effect.gen(function* () {
      const { link } = yield* linked
      const { host } = hostThat()
      const ask = (there: string, sent: string | null) =>
        leftByAlthar({ link, host, repository: repo, read: Effect.succeed(change), there, sent })
      assert.isFalse(yield* ask('a', null))
      assert.isTrue(yield* ask('a', 'a'))
      // Nothing Althar made since its push: a head elsewhere isn't its own.
      assert.isFalse(yield* ask('b', 'a'))
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('a host that can’t tell takes the head it said; an update read back is read from what it kept', () =>
    Effect.gen(function* () {
      const { link, projectId } = yield* linked
      const { host } = hostThat()
      yield* keepUpdate(projectId, URL, { from: 'a', base: null, head: 'b' })
      const ask = (there: string) => leftByAlthar({ link, host, repository: repo, read: Effect.succeed(change), there, sent: 'a' })
      assert.isTrue(yield* ask('b'))
      assert.deepStrictEqual(yield* readBacks(link.id), ['b'])
      // Read again, it is what was kept, with no host to ask.
      assert.isTrue(yield* ask('b'))
      assert.deepStrictEqual(yield* readBacks(link.id), ['b'])
      // Someone else's push on top of it is theirs.
      assert.isFalse(yield* ask('c'))
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('an update the host can’t answer for now is asked again on the next look, and kept once it says', () =>
    Effect.gen(function* () {
      const { link, projectId } = yield* linked
      let answering = false
      let reads = 0
      const { host, asked } = hostThat((candidate) =>
        answering
          ? Effect.succeed(candidate === 'm')
          : Effect.fail(new Failed({ product: 'github', reason: 'unreachable', message: 'later' })),
      )
      // Landed in the background: the host said no head, and the head there now is the candidate.
      yield* keepUpdate(projectId, URL, { from: 'a', base: 'main-1', head: null })
      const read = Effect.sync(() => {
        reads += 1
        return change
      })
      const ask = () => leftByAlthar({ link, host, repository: repo, read, there: 'm', sent: 'a' })
      assert.isFalse(yield* ask())
      assert.deepStrictEqual(yield* readBacks(link.id), [])
      answering = true
      assert.isTrue(yield* ask())
      assert.deepStrictEqual(asked, ['a->m@main-1', 'a->m@main-1'])
      assert.deepStrictEqual(yield* readBacks(link.id), ['m'])
      // The pull request is read once a look, and not at all once every update is read back.
      assert.strictEqual(reads, 2)
      assert.isTrue(yield* ask())
      assert.strictEqual(reads, 2)
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('a head the host says Althar didn’t make is kept as no one’s of Althar’s, and the read failing asks again', () =>
    Effect.gen(function* () {
      const { link, projectId } = yield* linked
      const { host, asked } = hostThat(() => Effect.succeed(false))
      yield* keepUpdate(projectId, URL, { from: 'a', base: 'main-1', head: 'b' })
      const failing = Effect.fail('gone')
      // The pull request can't be read: nothing is kept, and it is asked again.
      assert.isFalse(yield* leftByAlthar({ link, host, repository: repo, read: failing, there: 'b', sent: 'a' }))
      assert.deepStrictEqual(yield* readBacks(link.id), [])
      const ask = () => leftByAlthar({ link, host, repository: repo, read: Effect.succeed(change), there: 'b', sent: 'a' })
      assert.isFalse(yield* ask())
      assert.deepStrictEqual(yield* readBacks(link.id), [null])
      // Read back as no one's of Althar's, it isn't asked again.
      assert.isFalse(yield* ask())
      assert.deepStrictEqual(asked, ['a->b@main-1'])
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('one update after another: each from the head the last made, the next’s start the head one made where it said none', () =>
    Effect.gen(function* () {
      const { link, projectId } = yield* linked
      const { host, asked } = hostThat(() => Effect.succeed(true))
      // From a head that isn't Althar's: not one of its own, whatever it made.
      yield* keepUpdate(projectId, URL, { from: 'x', base: null, head: 'y' })
      // Landed in the background, its head read from where the next started.
      yield* keepUpdate(projectId, URL, { from: 'a', base: null, head: null })
      yield* keepUpdate(projectId, URL, { from: 'b', base: 'main-2', head: 'c' })
      // Asked of the head it started from: not landed yet, so read once it has.
      yield* keepUpdate(projectId, URL, { from: 'c', base: null, head: 'c' })
      const ask = (there: string) => leftByAlthar({ link, host, repository: repo, read: Effect.succeed(change), there, sent: 'a' })
      assert.isTrue(yield* ask('c'))
      assert.deepStrictEqual(asked, ['a->b', 'b->c@main-2'])
      assert.isFalse(yield* ask('y'))
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('an update with nowhere to keep it is said in the log, never failing the push it came with', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* linked
      yield* sql`ALTER TABLE observations RENAME TO observations_away`
      yield* keepUpdate(projectId, URL, { from: 'a', base: null, head: 'b' })
      yield* sql`ALTER TABLE observations_away RENAME TO observations`
      const [kept] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM observations WHERE kind = 'branch_updated'`
      assert.strictEqual(kept?.n, 0)
    }).pipe(Effect.provide(runtime())),
  )
})
