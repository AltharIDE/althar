import { setLocale } from '@althar/words'
import { afterEach, describe, expect, it } from 'vitest'

import { type NudgeCopy, nudgeBodyOf, nudgeCopyOf, nudgeCopyWire, nudgeWords } from '../../src/attention/nudgeCopy'

/*
 * A notification's body travels as the workspace says it and as which sentence it is, so the app says it in its own
 * language; a sentence or a fact the app doesn't know leaves the body as the workspace wrote it.
 */

afterEach(() => setLocale('en'))

const copies: ReadonlyArray<NudgeCopy> = [
  { key: 'usage', agent: 'Codex', step: 'settle' },
  { key: 'usage', agent: 'Codex', step: 'publish' },
  { key: 'stuck', step: 'review' },
  { key: 'waiting', asked: 'Which branch?' },
  { key: 'waiting', asked: '' },
  { key: 'question', asked: 'Which one?', more: 2 },
  { key: 'question', asked: '', more: 0 },
  { key: 'command', program: 'vercel deploy' },
  { key: 'reason', reason: '' },
  { key: 'issues', drafts: 0, changes: 1 },
  { key: 'abandoned', title: 'Fix the bar' },
  { key: 'abandoned' },
  { key: 'ready', said: 'Did it.' },
  { key: 'drafted', number: 12, author: 'ana' },
  { key: 'word', word: { key: 'found', findings: 3 } },
  { key: 'word', word: { key: 'checksStuck' } },
]

describe('a notification’s sentence', () => {
  it('says each sentence in English as a workspace did before it had a key', () => {
    expect(copies.map(nudgeWords)).toEqual([
      'Needs you: Codex ran out of usage while fixing what the review found',
      'Needs you: Codex ran out of usage',
      'Needs you: Review is stuck',
      'Needs you: Which branch?',
      'Needs you: A step waits on your answer',
      'Question: Which one? (and 2 more)',
      'Question',
      'Needs you: vercel deploy',
      'Needs you: An agent asks first',
      'An issue change to apply',
      'Fix the bar was abandoned',
      'A task it waits for was abandoned',
      'Ready: Did it.',
      'Review drafted: #12 by ana',
      'Review found 3',
      'Look at its checks',
    ])
  })

  it('comes back from the wire as it went', () => {
    for (const copy of copies) expect(nudgeCopyOf(nudgeCopyWire(copy))).toEqual(copy)
  })

  it('is said in the language in use, not as the workspace wrote it', () => {
    const wire = nudgeCopyWire({ key: 'question', asked: 'Which one?', more: 1 })
    setLocale('pseudo')
    // The pseudo-locale marks each sentence it says: one marked was said here, from the locale.
    expect(nudgeBodyOf({ body: 'Question: Which one? (and 1 more)', copy: wire })).toMatch(/^⟦.*⟧$/)
  })

  it('leaves the body as the workspace wrote it where the app doesn’t know the sentence or a fact it places', () => {
    const body = 'Something new'
    expect(nudgeBodyOf({ body })).toBe(body)
    expect(nudgeBodyOf({ body, copy: { key: 'somethingNew', with: {} } })).toBe(body)
    expect(nudgeBodyOf({ body, copy: { key: 'stuck', with: { step: 'deploy' } } })).toBe(body)
    expect(nudgeBodyOf({ body, copy: { key: 'issues', with: { drafts: 'two', changes: '0' } } })).toBe(body)
    expect(nudgeBodyOf({ body, copy: { key: 'word', with: { word: 'somethingNew' } } })).toBe(body)
  })
})
