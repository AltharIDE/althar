import { DatabaseSync } from 'node:sqlite'

import { canTransition, isTerminal, type Lifecycle } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'

import { madeIn, moving, workerAttemptLifecycle, workerRunLifecycle } from '../../../src/api/workerWorkspace/ledgerStates'

/*
 * The worker ledger's states move along lifecycles drawn beside it (api/workerWorkspace/ledgerStates.ts): each statement's
 * edges checked as it is prepared, so one its lifecycle doesn't draw fails the ledger's opening rather than a row's move.
 */

const ledger = () => {
  const db = new DatabaseSync(':memory:')
  db.exec('CREATE TABLE attempt (id TEXT PRIMARY KEY, fence TEXT NOT NULL, state TEXT NOT NULL, output TEXT) STRICT')
  return db
}

describe('the worker ledger’s lifecycles', () => {
  for (const lifecycle of [workerAttemptLifecycle, workerRunLifecycle] as ReadonlyArray<Lifecycle<string>>)
    it(`reach every state of a ${lifecycle.name} from where it starts, and never leave an end`, () => {
      const seen = new Set(lifecycle.starts)
      for (const state of seen) for (const next of lifecycle.edges[state] ?? []) seen.add(next)
      assert.deepStrictEqual([...seen].toSorted(), Object.keys(lifecycle.edges).toSorted())
      for (const state of Object.keys(lifecycle.edges))
        if (isTerminal(lifecycle, state)) for (const other of seen) assert.isFalse(canTransition(lifecycle, state, other))
    })

  it('moves a row only from where its statement says, fenced, once', () => {
    const db = ledger()
    db.prepare("INSERT INTO attempt VALUES ('a', 'f1', ?, NULL)").run(madeIn(workerAttemptLifecycle, 'queued', 'test').slice(1, -1))
    const offer = moving(db, workerAttemptLifecycle, 'attempt', { from: ['queued'], to: 'offered', where: 'id = ?', by: 'next' })
    const claim = moving(db, workerAttemptLifecycle, 'attempt', {
      from: ['offered'],
      to: 'claimed',
      where: 'id = ? AND fence = ?',
      returning: 'state',
      by: 'claim',
    })
    assert.strictEqual(offer.run('a').changes, 1)
    assert.strictEqual(offer.run('a').changes, 0)
    assert.isUndefined(claim.get('a', 'f2'))
    assert.deepStrictEqual({ ...claim.get('a', 'f1') }, { state: 'claimed' })
    const done = moving(db, workerAttemptLifecycle, 'attempt', {
      from: ['claimed'],
      to: 'succeeded',
      set: 'output = ?',
      where: 'id = ?',
      by: 'complete',
    })
    assert.strictEqual(done.run('done', 'a').changes, 1)
    assert.deepStrictEqual({ ...db.prepare('SELECT state, output FROM attempt').get() }, { state: 'succeeded', output: 'done' })
  })

  it('refuses a statement along an edge its lifecycle doesn’t draw, or a row made where it doesn’t start, as the ledger opens', () => {
    const db = ledger()
    assert.throws(
      () =>
        moving(db, workerAttemptLifecycle, 'attempt', { from: ['queued', 'claimed'], to: 'succeeded', where: 'id = ?', by: 'complete' }),
      "A worker attempt may not move from queued to succeeded, which its lifecycle doesn't draw: by complete",
    )
    assert.throws(
      () => moving(db, workerRunLifecycle, 'attempt', { from: ['exited'], to: 'active', where: 'id = ?', by: 'begin' }),
      "A worker run may not move from exited to active, which its lifecycle doesn't draw: by begin",
    )
    assert.throws(
      () => madeIn(workerAttemptLifecycle, 'claimed', 'enqueue'),
      "A worker attempt may not be made claimed, where its lifecycle doesn't start: by enqueue",
    )
  })
})
