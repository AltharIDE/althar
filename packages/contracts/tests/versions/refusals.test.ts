import { assert, describe, it } from '@effect/vitest'
import { Schema } from 'effect'

import { ApiError, codedError, ErrorCode, refusalOf, refusedAs } from '../../src/index'

/*
 * What a client decides an error by (src/versions/refusals.ts): its code, from a home of this release; from one of an
 * older release, which sends none, the reason and why it sent then; and from a newer one, whose code this client
 * doesn't know, the same.
 */

/** An error as a home of an older release sent it: its reason and why, its words, and no code. */
const before = (reason: string, message: string, why?: string) => new ApiError({ reason, message, ...(why === undefined ? {} : { why }) })

describe('a refusal', () => {
  it('is its code’s name and why, whatever reason it was sent by', () => {
    const taken = codedError({ _tag: 'PublishRefused', why: 'taken', remote: 'a/b', host: 'GitHub' })
    assert.deepStrictEqual(refusalOf(taken), { name: 'PublishRefused', why: 'taken' })
    assert.isTrue(refusedAs(taken, 'PublishRefused', 'taken'))
    assert.isFalse(refusedAs(taken, 'PublishRefused', 'has_remote'))
    // Sent by a reason a client released before codes knows it by.
    const snapshot = codedError({ _tag: 'WorkspaceSnapshotRefused', why: 'unavailable' }, { reason: 'WorkerUnavailable' })
    assert.isTrue(refusedAs(snapshot, 'WorkspaceSnapshotRefused'))
    // What isn't there, and a draft's state, as its why.
    assert.deepStrictEqual(refusalOf(codedError({ _tag: 'NotFound', what: 'picture' })), { name: 'NotFound', why: 'picture' })
    assert.isTrue(refusedAs(codedError({ _tag: 'NotFound' }), 'NotFound'))
  })

  it('is read from a home that sends no code by the reason and why it sent', () => {
    assert.isTrue(refusedAs(before('PushRefused', 'It has commits.', 'behind'), 'PushRefused', 'behind'))
    assert.isTrue(refusedAs(before('UndoRefused', 'These files changed.', 'edited'), 'UndoRefused', 'edited', 'edited_between'))
    assert.isFalse(refusedAs(before('UndoRefused', 'Nothing was undone.'), 'UndoRefused', 'edited', 'edited_between'))
    // By the code a reason it sent is named otherwise now.
    assert.isTrue(refusedAs(before('WorkerUnavailable', 'The worker is away.'), 'WorkspaceSnapshotRefused'))
    assert.isTrue(refusedAs(before('PairingLimit', 'Several pairing codes are active.'), 'PairingRefused', 'too_many'))
    // A document too large, which it said only in its words.
    assert.isTrue(refusedAs(before('DocumentRefused', 'This document is too large to show here.'), 'DocumentRefused', 'too_large'))
    assert.isFalse(refusedAs(before('DocumentRefused', 'This file isn’t in the task’s worktree.'), 'DocumentRefused', 'too_large'))
  })

  it('is read from a newer home whose code this client doesn’t know by the reason it sent', () => {
    const code = Schema.decodeUnknownSync(ErrorCode)({ _tag: 'PollClosed', poll: 'p' })
    const error = new ApiError({ reason: 'SessionRunning', message: 'An agent is already working on this task.', code })
    assert.deepStrictEqual(refusalOf(error), { name: 'SessionRunning' })
  })

  it('is nothing for what isn’t the API’s error', () => {
    assert.isUndefined(refusalOf(new Error('boom')))
    assert.isUndefined(refusalOf({ reason: 'NotFound' }))
    assert.isFalse(refusedAs(undefined, 'NotFound'))
  })
})
