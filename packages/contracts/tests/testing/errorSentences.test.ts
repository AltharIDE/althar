import { assert, describe, it } from '@effect/vitest'
import { Schema } from 'effect'

import { ApiError, codedError, codeWords, ErrorCode, errorWords, sendable, type SentCode } from '../../src/index'
import { listedCodes, PINNED_SENTENCES } from '../../src/testing'

/*
 * What a client of this release says of each code, word for word as a client released before codes read it: every
 * code the contract lists, each of its whys and each shape of its facts (src/testing/errorSentences.ts), through
 * `codeWords`, `errorWords` and `codedError`. Which codes and whys there are is read from the schema, so one added
 * without its sentence fails here. The runtime's tests hold the message it sends to the same sentences.
 */

const HOME = 'The workspace said it its own way.'
const UNSAID = 'Althar couldn’t do that.'

/** A code as it crosses and as a client reads it again. */
const crossed = (code: SentCode) => Schema.decodeUnknownSync(ErrorCode)(Schema.encodeSync(ErrorCode)(code))

describe('every code', () => {
  it('has its sentences pinned: each why, each fact left out, and each shape of its facts', () => {
    const listed = listedCodes()
    assert.lengthOf(listed, 100)
    for (const { tag, facts } of listed) {
      const pinned = PINNED_SENTENCES.filter(({ code }) => code._tag === tag).map(({ code }) => code as Readonly<Record<string, unknown>>)
      assert.isNotEmpty(pinned, `${tag} has no pinned sentence`)
      for (const fact of facts) {
        const said = pinned.map((code) => code[fact.name])
        for (const word of fact.words) assert.include(said, word, `${tag}'s ${fact.name} ${word} has no pinned sentence`)
        if (fact.optional) assert.include(said, undefined, `${tag} without its ${fact.name} has no pinned sentence`)
      }
    }
    // Every pinned code is one the contract lists, as it can be sent.
    for (const { code } of PINNED_SENTENCES) assert.deepStrictEqual(crossed(code), code, JSON.stringify(code))
  })

  it('is said in the words a client released before codes read, by its code and by an error made of it', () => {
    for (const { code, said } of PINNED_SENTENCES) {
      const name = JSON.stringify(code)
      assert.strictEqual(codeWords(code), said, name)
      // An error said by its code, whatever its home said; what only the workspace can say, by the workspace's message.
      assert.strictEqual(errorWords(new ApiError({ reason: code._tag, message: HOME, code })), said ?? HOME, name)
      assert.strictEqual(errorWords(new ApiError({ reason: code._tag, message: '', code })), said ?? UNSAID, name)
      const made = codedError(code)
      assert.deepStrictEqual([made.reason, made.message, made.code], [code._tag, said ?? UNSAID, code], name)
    }
  })

  it('says a fact it doesn’t know by the workspace’s message, and never as nothing', () => {
    for (const { tag, facts } of listedCodes())
      for (const fact of facts) {
        const [known] = PINNED_SENTENCES.filter(({ code }) => code._tag === tag)
        // As a newer workspace sends it: a word this client doesn't know, which it reads as `unknown`.
        const code = Schema.decodeUnknownSync(ErrorCode)({
          ...Schema.encodeSync(ErrorCode)(known?.code ?? { _tag: 'NoSession' }),
          [fact.name]: 'new',
        })
        assert.strictEqual((code as Readonly<Record<string, unknown>>)[fact.name], 'unknown', `${tag}'s ${fact.name}`)
        assert.isUndefined(codeWords(code), `${tag}'s ${fact.name}`)
        assert.strictEqual(errorWords(new ApiError({ reason: tag, message: HOME, code })), HOME)
        assert.strictEqual(errorWords(new ApiError({ reason: tag, message: ' ', code })), UNSAID)
      }
  })

  it('says one it doesn’t know, or none, by the workspace’s message, and never as nothing', () => {
    const unknown = Schema.decodeUnknownSync(ErrorCode)({ _tag: 'PollClosed', poll: 'p1' })
    assert.isUndefined(codeWords(unknown))
    assert.strictEqual(errorWords(new ApiError({ reason: 'PollClosed', message: HOME, code: unknown })), HOME)
    assert.strictEqual(errorWords(new ApiError({ reason: 'SessionFailed', message: HOME })), HOME)
    assert.strictEqual(errorWords(new ApiError({ reason: 'SessionFailed', message: '' })), UNSAID)
  })

  it('makes an error of a code named as it was before codes, with what it carried besides', () => {
    const made = codedError({ _tag: 'WorkspaceLacks', call: 'GetPlanUsage' }, { reason: 'WorkspaceLacks', detail: 'GetPlanUsage' })
    assert.deepStrictEqual([made.reason, made.detail], ['WorkspaceLacks', 'GetPlanUsage'])
    const mismatch = codedError(
      { _tag: 'ApiVersionMismatch', runtimeVersion: 2, clientVersion: 1 },
      { reason: 'ApiVersionMismatch', clientVersion: 1, runtimeVersion: 2, why: 'newer' },
    )
    assert.deepStrictEqual([mismatch.clientVersion, mismatch.runtimeVersion, mismatch.why], [1, 2, 'newer'])
    // Read from a newer workspace with a code this client doesn't know, it goes on without the code, all else as it was.
    const read = Schema.decodeUnknownSync(ApiError)({
      ...Schema.encodeSync(ApiError)(mismatch),
      code: { _tag: 'Renamed', from: 'ApiVersionMismatch' },
    })
    assert.deepStrictEqual(Schema.encodeSync(ApiError)(sendable(read)), {
      _tag: 'ApiError',
      reason: 'ApiVersionMismatch',
      message: 'This workspace runs a newer Althar than this one. Update this one, then connect again.',
      why: 'newer',
      clientVersion: 1,
      runtimeVersion: 2,
    })
  })
})
