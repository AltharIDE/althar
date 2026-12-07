import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { fromOutside } from '../src/model/model'
import { makeFakeService } from '../src/testing'
import { hostContract, mergeContract, releaseContract, trackerContract } from './contract'

const fake = makeFakeService({ pushUrl: (path) => `/tmp/fake/${path.join('/')}.git` })
fake.addRepository(['meridian', 'api'])
fake.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds like charges' })
let branches = 0

hostContract({
  name: 'The fake',
  host: fake,
  path: ['meridian', 'api'],
  branch: Effect.sync(() => `althar/contract-${(branches += 1)}`),
})
trackerContract({ name: 'The fake', tracker: fake, ref: 'MER-231' })

// Merging on each host's fake, as each merges: GitHub plainly and through its merge queue, GitLab with auto-merge and through
// its merge trains, Bitbucket Cloud plainly and through its merge queue, and Bitbucket Data Center with auto-merge.
for (const [name, product, queue] of [
  ['GitHub', 'github', false],
  ['GitHub with a merge queue', 'github', true],
  ['GitLab', 'gitlab', false],
  ['GitLab with merge trains', 'gitlab', true],
  ['Bitbucket Cloud', 'bitbucket_cloud', false],
  ['Bitbucket Cloud with a merge queue', 'bitbucket_cloud', true],
  ['Bitbucket Data Center', 'bitbucket_dc', false],
] as const) {
  const host = makeFakeService({ product })
  host.addRepository(['meridian', 'api'])
  if (queue) host.mergeQueue()
  mergeContract({
    name: `The fake as ${name}`,
    host,
    path: ['meridian', 'api'],
    ready: Effect.sync(() => host.addPullRequest({ path: ['meridian', 'api'], title: 'Retry refunds', author: 'you' }).number),
  })
}

// Releasing, as each host's adapter does it, on a fake of each: never on a real repository, where a tag and a release reach people.
for (const product of ['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc'] as const) {
  const host = makeFakeService({ product })
  const path = ['meridian', 'desktop']
  host.addRepository(path)
  let tags = 0
  releaseContract({
    name: `The ${product} fake`,
    host,
    path,
    otherCommit: '5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e',
    tagName: Effect.sync(() => `v0.7.${(tags += 1)}`),
    startRun: (tag) =>
      Effect.sync(() => {
        host.startRun(path, { ref: tag, gates: [{ name: 'release' }, { name: 'production', approvable: false }] })
      }),
    draft: (tag) => Effect.sync(() => void host.draftRelease(path, tag, ['Althar-arm64.dmg'])),
    failedRun: (tag) => Effect.sync(() => void host.startRun(path, { ref: tag, state: 'failed' })),
  })
}

// Only the fake files issues in the suite: a real service's contract would file real ones.
describe('The fake, filing issues', () => {
  it.effect('lists its repositories and the containers a test adds, and files an issue in one, labels and all', () =>
    Effect.gen(function* () {
      const service = makeFakeService()
      service.addRepository(['meridian', 'api'])
      assert.deepStrictEqual(service.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' }), {
        id: 'team-1',
        key: 'MER',
        name: 'Meridian',
      })
      service.addContainer({ id: 'list-1', name: 'Roadmap / To do' })
      assert.deepStrictEqual(yield* service.containers(), [
        { id: 'meridian/api', key: 'meridian/api', name: 'meridian/api' },
        { id: 'team-1', key: 'MER', name: 'Meridian' },
        { id: 'list-1', key: null, name: 'Roadmap / To do' },
      ])

      service.addIssue({ ref: 'MER-1', title: 'Already there' })
      const filed = yield* service.create('team-1', { title: 'Rate-limit refunds', body: 'They skip it.', labels: ['payments'] })
      assert.deepStrictEqual(
        [filed.ref, filed.title, filed.body, filed.labels, filed.container, filed.assignees],
        ['MER-2', 'Rate-limit refunds', 'They skip it.', ['payments'], 'Meridian', []],
      )
      assert.deepStrictEqual(yield* service.issue('MER-2'), filed)
      // Filed, not assigned: not among the account's own.
      assert.isFalse((yield* service.mine()).some((issue) => issue.ref === 'MER-2'))

      const inRepository = yield* service.create('meridian/api', { title: 'Checkout gives up', body: '', labels: [] })
      assert.deepStrictEqual([inRepository.ref, inRepository.key, inRepository.container], ['meridian/api#1', '#1', 'meridian/api'])
      const onList = yield* service.create('list-1', { title: 'A card', body: '', labels: [] })
      assert.deepStrictEqual([onList.ref, onList.container], ['list-1#1', 'Roadmap / To do'])
      assert.deepStrictEqual(
        service.created.map((issue) => issue.ref),
        ['MER-2', 'meridian/api#1', 'list-1#1'],
      )
    }),
  )

  it.effect('says a container isn’t there, and fails a filing when a test asks', () =>
    Effect.gen(function* () {
      const service = makeFakeService({ product: 'linear' })
      service.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
      assert.strictEqual((yield* Effect.flip(service.create('team-9', { title: 't', body: '', labels: [] }))).reason, 'not_found')
      service.failNext('create', 'forbidden', undefined, 403)
      const refused = yield* Effect.flip(service.create('team-1', { title: 't', body: '', labels: [] }))
      assert.deepStrictEqual([refused.reason, refused.status], ['forbidden', 403])
      service.failNext('containers', 'unreachable')
      assert.strictEqual((yield* Effect.flip(service.containers())).reason, 'unreachable')
      assert.lengthOf(service.created, 0)
      assert.deepStrictEqual(service.calls, ['create', 'create', 'containers'])
    }),
  )
})

// Someone else's pull request, as Althar reviews one it didn't open (docs/architecture/06).
describe('The fake, reviewing someone else’s pull request', () => {
  it.effect('reads who opened it and from where, posts reviews on an open one only, and refuses on a host without reviews', () =>
    Effect.gen(function* () {
      const service = makeFakeService()
      const repository = service.addRepository(['meridian', 'api'])
      const team = service.addPullRequest({ path: ['meridian', 'api'], title: 'Retry refunds', author: 'ana', baseSha: 'b45e' })
      const fork = service.addPullRequest({
        path: ['meridian', 'api'],
        title: 'Send back',
        author: 'ninemate',
        member: false,
        fork: ['ninemate', 'api'],
        headSha: 'd4c8ae4',
      })
      const gone = service.addPullRequest({ path: ['meridian', 'api'], title: 'Gone', author: 'ana', fork: [], state: 'merged' })
      const inside = yield* service.changeToReview(repository, team.number)
      assert.deepInclude(inside, { member: true, fork: null, baseSha: 'b45e', title: 'Retry refunds' })
      assert.strictEqual(inside.author?.login, 'ana')
      assert.isFalse(fromOutside(inside))
      const outside = yield* service.changeToReview(repository, fork.number)
      assert.deepStrictEqual(
        [outside.member, outside.fork, outside.headSha, outside.baseSha],
        [false, ['ninemate', 'api'], 'd4c8ae4', null],
      )
      assert.isTrue(fromOutside(outside))
      assert.deepStrictEqual((yield* service.changeToReview(repository, gone.number)).fork, [])
      assert.strictEqual((yield* Effect.flip(service.changeToReview(repository, 99))).reason, 'not_found')

      const review = {
        event: 'request_changes',
        body: 'Needs a test.',
        commit: 'd4c8ae4',
        comments: [{ path: 'a.ts', line: 3, body: 'Here.' }],
      } as const
      const posted = yield* service.postReview(repository, fork.number, review)
      assert.match(posted.url ?? '', /\/pull\/2#pullrequestreview-/)
      assert.deepStrictEqual(service.reviewsPosted, [{ number: fork.number, id: posted.id, review }])
      // Merged, or not there, nothing posts.
      assert.strictEqual((yield* Effect.flip(service.postReview(repository, gone.number, review))).reason, 'rejected')
      assert.strictEqual((yield* Effect.flip(service.postReview(repository, 99, review))).reason, 'not_found')
      service.failNext('postReview', 'unreachable')
      assert.strictEqual((yield* Effect.flip(service.postReview(repository, team.number, review))).reason, 'unreachable')
      assert.lengthOf(service.reviewsPosted, 1)

      const gitlab = makeFakeService({ product: 'gitlab', reviews: false })
      const project = gitlab.addRepository(['meridian', 'api'])
      gitlab.addPullRequest({ path: ['meridian', 'api'], title: 'x', author: 'ana' })
      assert.isFalse(gitlab.capabilities.reviews)
      assert.strictEqual((yield* Effect.flip(gitlab.changeToReview(project, 1))).reason, 'rejected')
      assert.strictEqual((yield* Effect.flip(gitlab.postReview(project, 1, review))).reason, 'rejected')
      assert.throws(() => gitlab.addPullRequest({ path: ['nobody', 'here'], title: 'x', author: 'ana' }))
    }),
  )
})

// Only the fake makes repositories in the suite: a real service's contract would make real ones, which can't be taken back.
describe('The fake, listing and making repositories', () => {
  it.effect('lists its repositories last pushed first, as each was added, and makes an empty one where the account may', () =>
    Effect.gen(function* () {
      const service = makeFakeService({ pushUrl: (path) => `/tmp/fake/${path.join('/')}.git` })
      service.addRepository(['meridian', 'old'], 'main', { archived: true, pushedAt: '2025-01-01T00:00:00.000Z' })
      service.addRepository(['meridian', 'api'], 'main', { private: true, description: 'The API', pushedAt: '2026-10-01T09:00:00.000Z' })
      service.addRepository(['you', 'scratch'])
      assert.deepStrictEqual(yield* service.repositories(), [
        {
          path: ['meridian', 'api'],
          description: 'The API',
          private: true,
          pushedAt: '2026-10-01T09:00:00.000Z',
          webUrl: 'https://github.com/meridian/api',
          archived: false,
        },
        {
          path: ['meridian', 'old'],
          description: null,
          private: false,
          pushedAt: '2025-01-01T00:00:00.000Z',
          webUrl: 'https://github.com/meridian/old',
          archived: true,
        },
        {
          path: ['you', 'scratch'],
          description: null,
          private: false,
          pushedAt: null,
          webUrl: 'https://github.com/you/scratch',
          archived: false,
        },
      ])
      assert.deepStrictEqual(yield* service.owners(), [{ id: 'you', name: 'You', kind: 'user' }])
      const meridian = { id: 'meridian', name: 'Meridian', kind: 'organization' } as const
      // An owner it isn't given is one the account may not make a repository in.
      assert.deepInclude(yield* Effect.flip(service.createRepository({ owner: meridian, name: 'atlas', private: true })), {
        reason: 'forbidden',
      })
      service.setOwners([{ id: 'you', name: 'You', kind: 'user' }, meridian])
      const made = yield* service.createRepository({ owner: meridian, name: 'atlas', private: true, description: 'Maps' })
      assert.deepStrictEqual(made.path, ['meridian', 'atlas'])
      assert.isTrue(made.canPush)
      assert.deepStrictEqual(yield* service.repository(['meridian', 'atlas']), made)
      assert.strictEqual((yield* service.pushTarget(made)).url, '/tmp/fake/meridian/atlas.git')
      assert.deepInclude((yield* service.repositories()).at(-1), {
        path: ['meridian', 'atlas'],
        private: true,
        description: 'Maps',
        pushedAt: null,
      })
      // One of that path already, whatever the case, is refused.
      assert.deepInclude(yield* Effect.flip(service.createRepository({ owner: meridian, name: 'API', private: false })), {
        reason: 'rejected',
      })
      assert.deepStrictEqual(service.repositoriesMade, [{ owner: meridian, name: 'atlas', private: true, description: 'Maps' }])
      // A failure a test asks for comes first, as for any call.
      service.failNext('owners', 'unreachable')
      assert.strictEqual((yield* Effect.flip(service.owners())).reason, 'unreachable')
    }),
  )

  it.effect('makes them where each product’s account would', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* makeFakeService({ product: 'bitbucket_cloud' }).owners(), [
        { id: 'you', name: 'You', kind: 'workspace' },
      ])
      assert.deepStrictEqual(yield* makeFakeService({ product: 'bitbucket_dc' }).owners(), [{ id: '~YOU', name: 'You', kind: 'user' }])
    }),
  )
})
