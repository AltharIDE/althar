import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { makeFakeService } from '../held'

/* The fake's releases beyond what the contract asks of every host (tests/contract.ts): branches moved, runs ended, and what isn't there. */

const PATH = ['Meridian', 'desktop']
const COMMIT = '5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e'

const HOSTS = ['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc'] as const

describe('the fake’s releases', () => {
  it.effect('read a branch, a tag or a commit as where it is', () =>
    Effect.gen(function* () {
      const fake = makeFakeService()
      const repository = fake.addRepository(PATH)
      const main = yield* fake.commitOf(repository, 'main')
      assert.match(main, /^[0-9a-f]{40}$/)
      fake.moveBranch(PATH, 'main', COMMIT)
      fake.moveBranch(PATH, 'next', main)
      assert.deepStrictEqual([yield* fake.commitOf(repository, 'main'), yield* fake.commitOf(repository, 'next')], [COMMIT, main])
      assert.strictEqual(yield* fake.commitOf(repository, 'C0FFEE1'), 'C0FFEE1')
      assert.strictEqual((yield* Effect.flip(fake.commitOf(repository, 'c0ffee'))).message, 'No commit or branch c0ffee')
      fake.tagByHand(PATH, 'v 1/0', COMMIT)
      assert.strictEqual((yield* fake.tag(repository, 'v 1/0'))?.url, 'https://github.com/Meridian/desktop/releases/tag/v%201%2F0')
      yield* fake.pushTag(repository, { name: 'v 1/0', commit: main, move: true })
      yield* fake.deleteTag(repository, 'v 1/0')
      yield* fake.deleteTag(repository, 'v 1/0')
      assert.deepStrictEqual(fake.tagsPushed, [
        { name: 'v 1/0', commit: COMMIT, moved: false },
        { name: 'v 1/0', commit: main, moved: true },
      ])
      assert.deepStrictEqual(fake.tagsDeleted, ['v 1/0'])
    }),
  )

  it.effect('are published on each host with what it takes', () =>
    Effect.gen(function* () {
      const files = [{ name: 'Althar.dmg', bytes: new Uint8Array([1, 2]), mediaType: 'application/octet-stream' }]
      for (const product of HOSTS) {
        const fake = makeFakeService({ product })
        const repository = fake.addRepository(PATH)
        // Before anything is there, and after it is tagged.
        yield* fake.release(repository, 'v1')
        yield* Effect.exit(fake.publishRelease(repository, 'v1', { files }))
        fake.tagByHand(PATH, 'v1', COMMIT)
        fake.draftRelease(PATH, 'v1', ['Althar.dmg'])
        fake.draftRelease(PATH, 'v2')
        yield* Effect.exit(fake.publishRelease(repository, 'v1', { name: 'One', notes: 'New.', files }))
        yield* Effect.exit(fake.publishRelease(repository, 'v1', { name: 'Again', files }))
        yield* Effect.exit(fake.publishRelease(repository, 'v2', {}))
        yield* fake.release(repository, 'v1')
        yield* fake.release(repository, 'v2')
        assert.strictEqual(fake.published.length, { github: 2, gitlab: 0, bitbucket_cloud: 1, bitbucket_dc: 0 }[product])
      }
      const gitlab = makeFakeService({ product: 'gitlab' })
      const project = gitlab.addRepository(PATH)
      gitlab.tagByHand(PATH, 'v1', COMMIT)
      assert.strictEqual((yield* gitlab.publishRelease(project, 'v1', {})).name, 'v1')
    }),
  )

  it.effect('wait on their runs, which end as CI ends them, and run again', () =>
    Effect.gen(function* () {
      for (const product of HOSTS) {
        const fake = makeFakeService({ product })
        const repository = fake.addRepository(PATH)
        fake.tagByHand(PATH, 'v1', COMMIT)
        const waiting = fake.startRun(PATH, {
          ref: 'v1',
          name: 'ship',
          gates: [{ name: 'one' }, { name: 'two', kind: 'manual_job' }, { name: 'three', approvable: false }],
        })
        const plain = fake.startRun(PATH, { ref: 'main' })
        assert.deepStrictEqual([waiting.sha, waiting.state, plain.sha, plain.state], [COMMIT, 'queued', null, 'running'])
        for (const gate of waiting.gates) {
          yield* Effect.exit(fake.approveRun(repository, waiting, gate))
          // Given already, it waits no more.
          yield* Effect.exit(fake.approveRun(repository, waiting, gate))
        }
        const gate = { id: 'x', name: 'x', kind: 'environment', approvable: true, url: null } as const
        yield* Effect.exit(fake.approveRun(repository, { ...waiting, id: '99' }, gate))
        yield* Effect.exit(fake.rerunFailed(repository, { ...waiting, id: '99' }))
        yield* Effect.exit(fake.rerunFailed(repository, waiting))
        fake.finishRun(waiting.id, 'failed')
        fake.finishRun('99', 'failed')
        yield* Effect.exit(fake.rerunFailed(repository, waiting))
        const [now] = yield* fake.runs(repository, 'v1')
        assert.strictEqual(now?.state, product === 'bitbucket_dc' ? 'failed' : 'running')
        assert.strictEqual(fake.approvals.length, product === 'github' || product === 'gitlab' ? 2 : 0)
        assert.strictEqual(fake.rerunRuns.length, product === 'bitbucket_dc' ? 0 : 1)
        assert.lengthOf(yield* fake.runs(repository, 'nowhere'), 0)
        // Waiting on one gate, given it goes on.
        const last = fake.startRun(PATH, { ref: 'v1', gates: [{ name: 'only' }] })
        yield* Effect.exit(fake.approveRun(repository, last, last.gates[0] ?? gate))
        yield* fake.runs(repository, 'v1')
      }
    }),
  )
})
