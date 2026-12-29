import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber } from 'effect'

import { ConnectorFailed } from '../../src/http/errors'
import { makeFakeService, told } from '../held'

/* The fake's checks, what is said on its pull requests, and how a call of it fails or waits where a test says. */

const PATH = ['meridian', 'api']

const opened = (options: Parameters<typeof makeFakeService>[0] = {}) => {
  const fake = makeFakeService(options)
  const repository = fake.addRepository(PATH)
  const change = fake.addPullRequest({ path: PATH, title: 'Rate-limit refunds', author: 'sam' })
  return { fake, repository, change }
}

const refusal = new ConnectorFailed({ product: 'github', reason: 'forbidden', status: 403, message: 'Must have admin rights' })

describe('the fake’s checks', () => {
  it.effect('are those a test set, with their logs, and run again for a reading once asked to', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      fake.setChecks(change.number, [
        { name: 'test', state: 'failed', log: 'It broke.', url: 'https://ci.example/1' },
        { name: 'lint', state: 'passed' },
        { name: 'build', state: 'failed', log: refusal },
      ])
      const read = () => fake.checks(repository, 'head-1')
      const [test, lint, build] = yield* read()
      assert.strictEqual(yield* fake.checkLog(repository, test!), 'It broke.')
      assert.isNull(yield* fake.checkLog(repository, lint!))
      assert.strictEqual((yield* Effect.flip(fake.checkLog(repository, build!))).message, 'Must have admin rights')
      assert.isNull(yield* fake.checkLog(repository, { ...test!, id: 'another' }))
      assert.isTrue(yield* fake.rerun(repository, test!))
      assert.deepStrictEqual(
        (yield* read()).map(({ state }) => state),
        ['running', 'passed', 'failed'],
      )
      assert.strictEqual((yield* read())[0]?.state, 'failed')
      assert.deepStrictEqual(fake.reruns, ['check-1-0'])
      // At another head, it is known by the one it opened with; a commit of no pull request has none.
      fake.pushTo(change.number, 'c0ffee1')
      assert.lengthOf(yield* read(), 3)
      assert.lengthOf(yield* fake.checks(repository, 'c0ffee1'), 3)
      assert.lengthOf(yield* fake.checks(repository, 'nowhere'), 0)
      fake.checksAt('nowhere', 'failed')
      const [said] = yield* fake.checks(repository, 'nowhere')
      assert.isTrue(yield* fake.rerun(repository, said!))
      assert.strictEqual((yield* fake.checks(repository, 'nowhere'))[0]?.state, 'running')
      assert.strictEqual((yield* fake.checks(repository, 'nowhere'))[0]?.state, 'failed')
    }),
  )

  it.effect('are those a host runs on each commit, where a test says, and on a branch’s', () =>
    Effect.gen(function* () {
      const { fake, repository } = opened({
        headOf: told<string>({ 1: 'c0ffee1' }) as (of: number) => string,
        checksFor: told({
          1: [
            { name: 'test', state: 'failed', startedAt: '2026-10-01T09:00:00.000Z', completedAt: null, log: 'It broke.' },
            { name: 'theirs', state: 'failed', rerun: false, url: 'https://ci.example/2' },
            { name: 'kept', state: 'failed', rerun: refusal },
          ] as const,
        }),
        checksOn: told({ deadbee: [{ name: 'main', state: 'passed', log: 'Fine.' }] as const }),
      })
      const [test, theirs, kept] = yield* fake.checks(repository, 'c0ffee1')
      assert.isTrue(yield* fake.rerun(repository, test!))
      assert.isFalse(yield* fake.rerun(repository, theirs!))
      assert.strictEqual((yield* Effect.flip(fake.rerun(repository, kept!))).message, 'Must have admin rights')
      assert.strictEqual((yield* fake.checks(repository, 'c0ffee1'))[0]?.state, 'running')
      const [main] = yield* fake.checks(repository, 'deadbee')
      assert.strictEqual(yield* fake.checkLog(repository, main!), 'Fine.')
      fake.addPullRequest({ path: PATH, title: 'Second', author: 'sam' })
      assert.lengthOf(yield* fake.checks(repository, 'head-2'), 0)
    }),
  )

  it.effect('don’t run again where the host can’t, or its builds are another service’s', () =>
    Effect.gen(function* () {
      const github = opened({ reruns: false })
      github.fake.setChecks(1, [{ name: 'test', state: 'failed' }])
      const [check] = yield* github.fake.checks(github.repository, 'head-1')
      assert.isFalse(yield* github.fake.rerun(github.repository, check!))
      const center = opened({ product: 'bitbucket_dc' })
      assert.strictEqual((yield* Effect.flip(center.fake.rerun(center.repository, check!))).product, 'bitbucket_dc')
      assert.isFalse(center.fake.capabilities.rerun)
    }),
  )
})

describe('what is said on the fake’s pull requests', () => {
  it.effect('is heard since a cursor, comments and reviews, whoever says it', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      assert.strictEqual((yield* fake.activity(repository, change.number, null)).cursor, '')
      const first = fake.commentAs(change.number, 'ana', 'Why?')
      const line = fake.commentAs(change.number, 'passer-by', 'Here.', { path: 'a.ts', line: 3, member: false })
      const bot = fake.commentAs(change.number, 'renovate', 'Hello.', { bot: true })
      const mine = fake.commentAs(change.number, 'you', 'Because.')
      const review = fake.reviewAs(change.number, 'ana', 'approved')
      assert.deepStrictEqual([line.threadId, line.member, bot.author.bot, mine.author.id], [line.id, false, true, '1'])
      const heard = yield* fake.activity(repository, change.number, line.at)
      assert.deepStrictEqual(
        heard.comments.map(({ id }) => id),
        [line.id, bot.id, mine.id],
      )
      assert.strictEqual(heard.cursor, review.at)
      assert.strictEqual((yield* fake.activity(repository, change.number, '2026-11-30T00:00:00.000Z')).cursor, '2026-11-30T00:00:00.000Z')
      fake.deleteComment(change.number, first.id)
      fake.deleteComment(99, first.id)
      assert.lengthOf(fake.commentsOn(change.number), 3)
      assert.lengthOf(fake.commentsOn(99), 0)
      assert.throws(() => fake.commentAs(99, 'ana', 'Where?'), 'No change 99')
    }),
  )

  it.effect('is edited by who said it alone, and in a thread stays as it is', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      const theirs = fake.commentAs(change.number, 'ana', 'Why?')
      const inThread = yield* fake.reply(repository, change.number, { body: 'There.', threadId: 't-1' })
      const mine = yield* fake.reply(repository, change.number, { body: 'Because.', threadId: null })
      assert.strictEqual((yield* fake.editComment!(repository, change.number, mine.id, 'So.')).body, 'So.')
      for (const [id, reason] of [
        [theirs.id, 'forbidden'],
        [inThread.id, 'not_found'],
        ['99', 'not_found'],
      ] as const)
        assert.strictEqual((yield* Effect.flip(fake.editComment!(repository, change.number, id, 'So.'))).reason, reason)
      assert.strictEqual((yield* Effect.flip(fake.editComment!(repository, 99, mine.id, 'So.'))).reason, 'not_found')
      assert.deepStrictEqual(
        fake.commentsOn(change.number).map(({ body }) => body),
        ['Why?', 'There.', 'So.'],
      )
    }),
  )

  it.effect('takes pictures where the host does', () =>
    Effect.gen(function* () {
      const picture = { name: 'a shot.png', mediaType: 'image/png', bytes: new Uint8Array([1, 2, 3]) }
      const { fake, repository } = opened()
      const url = yield* fake.uploadPicture!(repository, picture)
      assert.strictEqual(url, 'https://fake.example/meridian/api/assets/1/a%20shot.png')
      assert.deepStrictEqual(fake.uploads, [{ name: 'a shot.png', mediaType: 'image/png', bytes: 3, url }])
      const cloud = opened({ product: 'bitbucket_cloud' })
      assert.strictEqual((yield* Effect.flip(cloud.fake.uploadPicture!(cloud.repository, picture))).reason, 'rejected')
    }),
  )
})

describe('a call of the fake', () => {
  it.effect('fails once, as a test says: with when to try again, in the host’s words, after some go through', () =>
    Effect.gen(function* () {
      const { fake, repository } = opened()
      fake.failNext('account', 'rate_limited', '2026-10-01T10:00:00.000Z', 429, { message: 'Slow down', after: 1 })
      yield* fake.account
      const { message, retryAt, status } = yield* Effect.flip(fake.account)
      assert.deepStrictEqual([message, retryAt, status], ['Slow down', '2026-10-01T10:00:00.000Z', 429])
      assert.strictEqual((yield* fake.account).login, 'you')
      assert.strictEqual((yield* Effect.flip(fake.pushTarget(repository))).message, 'The fake takes no pushes')
      assert.deepStrictEqual(fake.calls, ['account', 'account', 'account', 'pushTarget'])
    }),
  )

  it.effect('waits for what a test says it does, recorded as it began', () =>
    Effect.gen(function* () {
      const gate = yield* Deferred.make<void>()
      const { fake } = opened({ waitsFor: (method) => (method === 'account' ? Deferred.await(gate) : Effect.void) })
      const asked = yield* Effect.forkChild(fake.account)
      yield* Effect.yieldNow
      assert.isUndefined(asked.pollUnsafe())
      yield* Deferred.succeed(gate, undefined)
      assert.strictEqual((yield* Fiber.join(asked)).login, 'you')
    }),
  )
})

describe('a fake’s repositories', () => {
  it.effect('are the account’s to push to, or not, forks where a test says, and as many as its token reaches', () =>
    Effect.gen(function* () {
      const fake = makeFakeService({
        product: 'gitlab',
        account: { id: '7', login: 'ana', name: null },
        webUrl: 'https://git.example',
      })
      fake.addRepository(PATH, 'trunk')
      fake.letPush(PATH, false)
      fake.letPush(['nobody', 'here'], false)
      fake.forkFrom(PATH, ['upstream', 'api'], { addresses: ['https://git.example/upstream/api.git'], source: ['root', 'api'] })
      assert.deepInclude(yield* fake.repository(PATH), {
        canPush: false,
        defaultBranch: 'trunk',
        webUrl: 'https://git.example/meridian/api',
        parent: {
          path: ['upstream', 'api'],
          addresses: ['https://git.example/upstream/api.git'],
          source: { path: ['root', 'api'] },
        },
      })
      fake.forkFrom(PATH, ['upstream', 'api'])
      fake.forkFrom(PATH, null)
      fake.forkFrom(['nobody', 'here'], null)
      assert.isNull((yield* fake.repository(PATH)).parent)
      assert.deepStrictEqual(yield* fake.reach!(), { limited: null })
      fake.limitReach({ by: 'token', url: null, owner: 'meridian' })
      yield* fake.reach!()
      fake.limitReach(null)
      assert.deepStrictEqual(yield* fake.owners(), [{ id: 'ana', name: 'ana', kind: 'user' }])
      const own = yield* fake.createRepository({
        owner: { id: 'ana', name: 'ana', kind: 'user' },
        name: 'notes',
        private: false,
        description: '',
      })
      assert.strictEqual(own.webUrl, 'https://git.example/ana/notes')
      // Added again, a repository is in place of the one of its path.
      fake.addRepository(['Meridian', 'api'])
      assert.deepStrictEqual((yield* fake.repository(PATH)).path, ['Meridian', 'api'])
      assert.lengthOf(yield* fake.repositories(), 2)
    }),
  )

  it('say what each product’s host and tracker do', () => {
    for (const product of [
      'github',
      'gitlab',
      'bitbucket_cloud',
      'bitbucket_dc',
      'linear',
      'jira_cloud',
      'jira_dc',
      'trello',
      'clickup',
    ] as const) {
      const fake = makeFakeService({ product })
      assert.isTrue(fake.capabilities.links)
      assert.strictEqual(fake.words.prefix, product === 'gitlab' ? '!' : '#')
      assert.isString(fake.releasing)
    }
    const narrow = makeFakeService({
      product: 'linear',
      changes: ['status', 'labels'],
      creates: ['status', 'due'],
      reviews: true,
      pictures: true,
    })
    assert.deepStrictEqual([narrow.capabilities.changes, narrow.capabilities.creates], [['status', 'labels'], ['status']])
  })
})
