import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import {
  commentBody,
  earlierAfter,
  isScreenshotsComment,
  type PostedShot,
  updatedNote,
} from '../../../src/workflow/pullRequests/screenshotsComment'

/*
 * The comment that shows a task's screenshots on its pull request, kept for the Rust to write the same (apps/runtime/crates/
 * workflow/src/pull_requests/screenshots_comment.rs).
 */

const HEAD = 'abcdef1234567890'

const shot = (key: string, digest: string, more: Partial<PostedShot> = {}): PostedShot => ({
  key,
  caption: `${key.replace(':before', '')} · A view`,
  digest,
  url: `https://example.test/${digest}.png`,
  head: HEAD,
  ...more,
})

const SHOWN: Readonly<Record<string, ReadonlyArray<PostedShot>>> = {
  none: [],
  'one alone': [shot('A1', '1')],
  'two in a row': [shot('A1', '1'), shot('B1', '2')],
  'three, the last alone': [shot('A1', '1'), shot('B1', '2'), shot('C1', '3')],
  'a pair, its after first': [shot('A1', '2'), shot('A1:before', '1')],
  'a pair between two others': [shot('A1', '1'), shot('B1:before', '2'), shot('C1', '3'), shot('B1', '4')],
  'a before alone': [shot('A1:before', '1')],
  'captions that say which they are': [
    shot('A1:before', '1', { caption: 'before the fix' }),
    shot('A1', '2', { caption: 'After · with "quotes" & <tags>' }),
  ],
  'one of several lines': [shot('A1', '1', { caption: '  A1 ·\n two\t lines \u00a0 ', url: 'https://example.test/a?b="1"&c=<2>' })],
  'one left out, and one said to be smaller': [
    shot('A1', '1', { url: '', note: 'Left out: one.png. GitHub said: <no> & more' }),
    shot('B1', '2', { url: '' }),
    shot('C1', '3', { note: 'Resized for upload' }),
    shot('D1', '4', { note: '' }),
  ],
  'one of a commit not known': [shot('A1', '1', { head: null })],
}

const EARLIER: Readonly<Record<string, readonly [ReadonlyArray<PostedShot>, ReadonlyArray<PostedShot>, ReadonlyArray<PostedShot>]>> = {
  'one taken again': [[shot('A1', '1'), shot('B1', '2')], [shot('A1', '0', { head: null })], [shot('A1', '3'), shot('B1', '2')]],
  'one gone, with what it was': [[shot('A1', '1'), shot('B1', '2')], [shot('B1', '0'), shot('A1', '9')], [shot('A1', '1')]],
  'more than are kept': [[shot('A1', '1')], Array.from({ length: 30 }, (_, n) => shot('A1', `was${n}`)), [shot('A1', '3')]],
}

describe('a task’s screenshots, as their comment has them', () => {
  const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/screenshots.json', import.meta.url))
  afterAll(kept)

  for (const [name, shown] of Object.entries(SHOWN))
    it(`shows ${name}`, () => {
      for (const [n, head] of [HEAD, null].entries()) {
        const input = { shown, earlier: shown.slice(0, 2), head }
        vector(`comment ${name}/${n}`, input, commentBody(input))
      }
      vector(`bare ${name}`, { shown, earlier: [], head: HEAD }, commentBody({ shown, earlier: [], head: HEAD }))
    })

  for (const [name, [shown, earlier, posted]] of Object.entries(EARLIER))
    it(`keeps ${name}`, () => vector(`earlier ${name}`, { shown, earlier, posted }, earlierAfter(shown, earlier, posted)))

  it('tells reviewers how many changed', () => {
    for (const [n, [changed, url]] of (
      [
        [1, 'https://example.test/1'],
        [3, null],
      ] as const
    ).entries())
      vector(`updated ${n}`, { changed, url }, updatedNote(changed, url))
  })

  it('is found by its mark', () => {
    for (const [n, body] of [
      commentBody({ shown: [], earlier: [], head: null }),
      '\n\u00a0 <!-- althar:screenshots -->',
      'No <!-- althar:screenshots -->',
    ].entries())
      vector(`marked ${n}`, body, isScreenshotsComment(body))
  })
})
