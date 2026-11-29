import type { CodeHost } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { keepUpdate, leftByAlthar } from '../src/branchUpdates'
import { timestamp } from '../src/records'
import { runtime, task } from './support'

/*
 * Althar's own updates of a pull request's branch on its host (ADR-081's
 * update_branch): kept on the pull request's link as asked, read back once,
 * so the merge each made counts as Althar's and not as someone else's push.
 * Where the host can tell, a head is Althar's only where it is the merge of
 * the target into the head Althar asked from. The host here is a fake, whose
 * merge of a target into `from` has the head `from+…`.
 */

const PATH = ['meridian', 'api']
const PULL = 'https://github.com/meridian/api/pull/42'
const SENT = 'a'.repeat(40)

/** A task's link to its pull request, as the store has it. */
const linked = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const { project, task: created } = yield* task('Retry checkout')
  const id = yield* newId(Ids.externalLink)
  const at = yield* timestamp
  yield* sql`INSERT INTO external_links ${sql.insert({
    id,
    projectId: project.projectId,
    taskId: created.taskId,
    product: 'github',
    kind: 'change',
    externalId: '42',
    ref: '#42',
    key: '#42',
    url: PULL,
    snapshot: '{}',
    createdAt: at,
    updatedAt: at,
  })}`
  return { projectId: project.projectId, link: { id, projectId: project.projectId, product: 'github' } }
})

/**
 * A fake GitHub with the repository and its pull request, and how many times it was asked whether a head is Althar's
 * merge. `read` is the pull request as the host has it now.
 */
const github = (product: 'github' | 'gitlab' = 'github') =>
  Effect.sync(() => {
    const fake = makeFakeService({ product })
    const repository = fake.addRepository(PATH)
    const pull = fake.addPullRequest({ path: PATH, title: 'Retry checkout', author: 'you' })
    let asked = 0
    const host: CodeHost = {
      ...fake,
      ...(fake.madeFrom === undefined
        ? {}
        : {
            madeFrom: (...args: Parameters<NonNullable<CodeHost['madeFrom']>>) => {
              asked += 1
              return fake.madeFrom!(...args)
            },
          }),
    }
    return { host, repository, read: fake.change(repository, pull.number), asked: () => asked }
  })

const readsBack = (linkId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ made: string | null }>`
      SELECT json_extract(payload, '$.made') AS made FROM observations
      WHERE subject_type = 'external_link' AND subject_id = ${linkId} AND kind = 'branch_update_read' ORDER BY rowid`,
  )

describe('a pull request’s branch, left by Althar', () => {
  it.live('is where Althar last pushed it, and never where it never pushed', () =>
    Effect.gen(function* () {
      const { link } = yield* linked
      const { host, repository, read, asked } = yield* github()
      const look = (there: string, sent: string | null) => leftByAlthar({ link, host, repository, read, there, sent })
      assert.isTrue(yield* look(SENT, SENT))
      assert.isFalse(yield* look(SENT, null))
      // Moved, with no update of Althar's on record: someone else's push.
      assert.isFalse(yield* look('b'.repeat(40), SENT))
      assert.strictEqual(asked(), 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('where the host can’t tell whose a head is, is at the head it said its update made, read back once', () =>
    Effect.gen(function* () {
      const { projectId, link } = yield* linked
      // GitLab says the head its update made, and can't tell whose a head is.
      const { host, repository, read: now } = yield* github('gitlab')
      assert.notProperty(host, 'madeFrom')
      const made = 'c'.repeat(40)
      yield* keepUpdate(projectId, PULL, { from: SENT, base: 'd'.repeat(40), head: made })
      let reads = 0
      const read = Effect.tap(now, () =>
        Effect.sync(() => {
          reads += 1
        }),
      )
      const look = (there: string) => leftByAlthar({ link, host, repository, read, there, sent: SENT })
      assert.isTrue(yield* look(made))
      assert.deepStrictEqual(yield* readsBack(link.id), [{ made }])
      // Read back, it is kept: looked at again, it is Althar's still, and nothing is asked of the host.
      assert.isTrue(yield* look(made))
      assert.isFalse(yield* look('e'.repeat(40)))
      assert.lengthOf(yield* readsBack(link.id), 1)
      assert.strictEqual(reads, 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('where its update lands in the background, is Althar’s only where the host says it is that merge', () =>
    Effect.gen(function* () {
      const { projectId, link } = yield* linked
      const { host, repository, read, asked } = yield* github()
      yield* keepUpdate(projectId, PULL, { from: SENT, base: null, head: null })
      const look = (there: string) => leftByAlthar({ link, host, repository, read, there, sent: SENT })
      // Someone else's push, not a merge from where Althar asked: read back as not Althar's, and asked only once.
      assert.isFalse(yield* look('b'.repeat(40)))
      assert.isFalse(yield* look('b'.repeat(40)))
      assert.deepStrictEqual(yield* readsBack(link.id), [{ made: null }])
      assert.strictEqual(asked(), 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('follows one update after another, each from where the last one left it', () =>
    Effect.gen(function* () {
      const { projectId, link } = yield* linked
      const { host, repository, read, asked } = yield* github()
      const first = `${SENT}+m1`
      const second = `${first}+m2`
      // One kept from someone else's head, never Althar's: passed over.
      yield* keepUpdate(projectId, PULL, { from: 'f'.repeat(40), base: null, head: null })
      // Asked from Althar's push, not landed before it was asked again from there; then one from where that landed.
      yield* keepUpdate(projectId, PULL, { from: SENT, base: null, head: null })
      yield* keepUpdate(projectId, PULL, { from: SENT, base: null, head: first })
      yield* keepUpdate(projectId, PULL, { from: first, base: null, head: null })
      const look = (there: string) => leftByAlthar({ link, host, repository, read, there, sent: SENT })
      assert.isTrue(yield* look(second))
      // Each landed merge read back once: the first to where the next started, the second at the branch now.
      const made = (yield* readsBack(link.id)).map((row) => row.made)
      assert.deepStrictEqual(made, [first, second])
      assert.strictEqual(asked(), 2)
      // Looked at again, each is read as it was kept; the first merge is still Althar's too.
      assert.isTrue(yield* look(second))
      assert.isTrue(yield* look(first))
      assert.isFalse(yield* look(`${second}+someone`))
      assert.strictEqual(asked(), 2)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('where the host isn’t answering now, asks again on the next look', () =>
    Effect.gen(function* () {
      const { projectId, link } = yield* linked
      const { host, repository, read } = yield* github()
      yield* keepUpdate(projectId, PULL, { from: SENT, base: null, head: null })
      const there = `${SENT}+m1`
      const offline = leftByAlthar({ link, host, repository, read: Effect.fail('offline'), there, sent: SENT })
      assert.isFalse(yield* offline)
      assert.deepStrictEqual(yield* readsBack(link.id), [])
      assert.isTrue(yield* leftByAlthar({ link, host, repository, read, there, sent: SENT }))
      assert.deepStrictEqual(yield* readsBack(link.id), [{ made: there }])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('kept for no link, or where the store can’t keep it, fails nothing of the update’s', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* linked
      yield* keepUpdate(projectId, 'https://github.com/meridian/api/pull/7', { from: SENT, base: null, head: null })
      const [none] = yield* sql<{ count: number }>`SELECT count(*) AS count FROM observations WHERE kind = 'branch_updated'`
      assert.strictEqual(none?.count, 0)
      // The store fails: said in the log, and the update it kept goes on as made.
      yield* sql`DROP TABLE observations`
      assert.isUndefined(yield* keepUpdate(projectId, PULL, { from: SENT, base: null, head: null }))
    }).pipe(Effect.provide(runtime())),
  )
})
