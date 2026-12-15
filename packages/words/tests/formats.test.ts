import { afterEach, describe, expect, it, vi } from 'vitest'

import { formats } from '../src/formats'

afterEach(() => vi.unstubAllGlobals())

describe('what a locale builds its sentences with', () => {
  const { number, plural, list } = formats('en-GB')
  const files = (n: number) => plural(n, { one: '1 file', other: `${number(n)} files` })

  it('writes numbers, counts and lists the locale’s way', () => {
    expect(number(1234567)).toBe('1,234,567')
    expect([files(0), files(1), files(2), files(1000)]).toEqual(['0 files', '1 file', '2 files', '1,000 files'])
    expect(list(['a', 'b', 'c'])).toBe('a, b and c')
    expect(list(['a', 'b'], 'disjunction')).toBe('a or b')
  })

  it('takes a locale’s other forms where it has them, and `other` where a form is left out', () => {
    const arabic = formats('ar')
    expect(arabic.plural(2, { two: 'two', other: 'many' })).toBe('two')
    expect(arabic.plural(1, { other: 'many' })).toBe('many')
  })

  it('says English’s forms where the engine has no plural or list rules, as React Native’s has none', () => {
    vi.stubGlobal('Intl', {})
    const bare = formats('en-GB')
    expect([bare.plural(1, { one: 'one', other: 'other' }), bare.plural(2, { one: 'one', other: 'other' })]).toEqual(['one', 'other'])
    expect([bare.list([]), bare.list(['a']), bare.list(['a', 'b', 'c']), bare.list(['a', 'b'], 'disjunction')]).toEqual([
      '',
      'a',
      'a, b and c',
      'a or b',
    ])
  })
})
