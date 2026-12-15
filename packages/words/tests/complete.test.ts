import { describe, expect, it } from 'vitest'

import { en } from '../src/en/index'
import { locales, wordsIn } from '../src/index'
import { gapsIn } from '../src/locale'

/* A locale held to English where the type check cannot: an extra nested key, a sentence that drops a parameter. */

const english = {
  tag: 'en-GB',
  plain: 'Hello',
  count: (n: number) => `${n}`,
  pair: ['one', 'two'],
  short: ['one'],
  nested: { ask: (who: string, what: string) => `${who} ${what}` },
}

describe('a locale against English', () => {
  it('matches, an extra parameter included', () => {
    expect(gapsIn(english, { ...english, count: (n: number, _spare: string) => `${n}` })).toEqual([])
    expect(gapsIn(en, en)).toEqual([])
    for (const tag of locales) expect(gapsIn(en, wordsIn(tag))).toEqual([])
  })

  it('names an extra key, a missing one, a short list and a sentence that is not one', () => {
    const locale = {
      spare: true,
      plain: 1,
      count: 'files',
      pair: ['only'],
      short: ['one', 'two'],
      nested: 'no',
    }
    expect(gapsIn(english, locale)).toEqual([
      'spare is not in English',
      'tag is missing',
      'plain is a number, where English is a string',
      'count is not a sentence',
      'pair[1] is missing',
      'short[1] is not in English',
      'nested is not a group of words',
    ])
  })

  it('names a sentence that drops a parameter, and a list or a group that is not one', () => {
    const locale = {
      ...english,
      count: () => 'files',
      pair: 'both',
      nested: { ask: (who: string) => who, more: 'x' },
    }
    expect(gapsIn(english, locale)).toEqual([
      'count takes 0, where English takes 1',
      'pair is not a list',
      'nested.more is not in English',
      'nested.ask takes 1, where English takes 2',
    ])
    expect(gapsIn(english, Object.create(null))).toEqual(['the locale is not a group of words'])
  })
})
