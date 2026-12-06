import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { sayMissingMcp } from '../../../src/store/threads/threads'
import { missingMcpKey, missingMcpWords } from '../../../src/store/words/words'
import { notices, runtime, task } from '../../support/support'

describe('the words and the key', () => {
  it('says one missing server by its name, several listed, in the worker’s display name', () => {
    assert.deepStrictEqual(missingMcpWords('hermes-box', ['playwright']), { title: 'playwright isn’t on hermes-box.', description: null })
    const many = missingMcpWords('hermes-box', ['playwright', 'site-browser', 'node_repl'])
    assert.strictEqual(many.title, '3 of its MCP servers aren’t on hermes-box.')
    assert.strictEqual(many.description, 'playwright, site-browser, node_repl')
  })

  it('keys by the worker’s id and the set, whatever the order, and by nothing where none is missing', () => {
    assert.strictEqual(missingMcpKey('w1', ['x', 'y']), missingMcpKey('w1', ['y', 'x']))
    assert.notStrictEqual(missingMcpKey('w1', ['x', 'y']), missingMcpKey('w1', ['x']))
    assert.notStrictEqual(missingMcpKey('w1', ['x']), missingMcpKey('w2', ['x']))
    assert.notStrictEqual(missingMcpKey('w1', ['a,b']), missingMcpKey('w1', ['a', 'b']))
    assert.strictEqual(missingMcpKey('w1', []), null)
  })
})

describe('a thread says what a worker lacks once', () => {
  it.effect(
    'says a set at first, not again unchanged or under a new name, again where it changes or comes back after a healthy start',
    () =>
      Effect.gen(function* () {
        const { project, task: made } = yield* task()
        const place = { projectId: project.projectId as ProjectId, threadId: made.threadId }
        const start = (name: string, names: ReadonlyArray<string>) => sayMissingMcp(place, 'w1', name, names)
        const said = () =>
          Effect.map(notices(place.threadId), (rows) => rows.filter((row) => row.severity === 'info').map((row) => row.title))

        yield* start('hermes-box', ['playwright'])
        assert.deepStrictEqual(yield* said(), ['playwright isn’t on hermes-box.'])
        yield* start('hermes-box', ['playwright'])
        yield* start('renamed-box', ['playwright'])
        assert.lengthOf(yield* said(), 1, 'unchanged, and a rename of the same worker, say nothing')
        yield* start('hermes-box', ['playwright', 'node_repl'])
        assert.lengthOf(yield* said(), 2, 'a changed set')
        yield* start('hermes-box', [])
        assert.lengthOf(yield* said(), 2, 'a healthy start says nothing')
        yield* start('hermes-box', ['playwright', 'node_repl'])
        assert.lengthOf(yield* said(), 3, 'missing again after a healthy start')
      }).pipe(Effect.provide(runtime(':memory:'))),
  )
})
