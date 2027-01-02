import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { asksForReview } from '../../src/coordinator/coordinator'
import { seeded } from '../kit/git/vectors/hostile'

/*
 * Whether the person's words ask for a pull request to be reviewed, kept for the Rust to read them the same
 * (apps/runtime/crates/coordinator/src/tools/words.rs).
 */

const { below, pick } = seeded(20_261_230)

const BEFORE = [
  '',
  'please ',
  'no ',
  'No  ',
  'without ',
  'without a ',
  'skip ',
  'skip the ',
  'needs no ',
  'know ',
  'no-',
  'it is up for ',
  'a pre',
  'é',
]
const REVIEW = ['review', 'Review', 'reviews', 'reviewing', 'REVIEW', 'reviewer', 'reviewed', 're-review']
const AFTER = [
  '',
  ' ',
  ' it',
  ' comments',
  '  comment',
  ' commentary',
  ' feedback',
  ' findings',
  ' thread',
  ' threads',
  ' notes',
  ' needed',
  '\ncomments',
  ', comments',
]
const NAMED = [
  '',
  '#12',
  ' #12',
  '(#12)',
  ' x#12',
  ' PR 12',
  ' PR#12',
  ' pr # 12',
  ' MR !9',
  ' MR9',
  ' !31',
  ' # 12',
  ' #12a',
  ' SPR 12',
  ' /pull/717',
  ' https://host.test/acme/api/-/merge_requests/9',
  ' /pull-requests/',
  ' /pulls/3x',
]

describe('a review asked for, held for the Rust', () => {
  const kept = vectors(new URL('../../../../apps/runtime/crates/coordinator/tests/vectors/askedReview.json', import.meta.url))
  afterAll(() => kept.kept())

  it('reads each', () => {
    for (let at = 0; at < 800; at++) {
      const one = () => `${pick(BEFORE)}${pick(REVIEW)}${pick(AFTER)}`
      const words = [one(), ...(below(3) === 0 ? [one()] : [])].join(pick([' ', '. ', '\n']))
      const said = below(4) === 0 ? `${pick(NAMED)} ${words}` : `${words}${pick(NAMED)}`
      kept.vector(`words ${at + 1}`, said, asksForReview(said))
    }
  })
})
