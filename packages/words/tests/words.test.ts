import { afterEach, describe, expect, it } from 'vitest'

import { chooseLocale, datesIn, inEnglish, locale, locales, setLocale, words, wordsIn } from '../src/index'

afterEach(() => setLocale('en'))

describe('the words in use', () => {
  it('are English until a process says otherwise, and for a tag there is no locale for', () => {
    expect(locale).toBe('en')
    setLocale('xx')
    expect(locale).toBe('en')
    setLocale('toString')
    expect(locale).toBe('en')
    expect(datesIn).toBeUndefined()
    expect(locales).toContain('en')
    expect(chooseLocale('system', ['de-DE'])).toBe('en')
  })

  it('are marked and accented in the pseudo-locale, sentences and their parts too', () => {
    const plain = words.kit.thread.stuck
    setLocale('pseudo')
    expect(locale).toBe('pseudo')
    expect(words.kit.thread.stuck.kicker).toBe('⟦Stúck⟧')
    expect(words.kit.thread.stuck.retried('Codex')).toBe('⟦Cóntínúíng wíth Códéx⟧')
    expect(plain.kicker).toBe('Stuck')
    expect(words.tag).toBe('en-GB')
  })

  it('can be read in English whatever is in use, for what another process said in it', () => {
    setLocale('pseudo')
    expect(inEnglish(() => words.kit.thread.stuck.kicker)).toBe('Stuck')
    expect(words.kit.thread.stuck.kicker).toBe('⟦Stúck⟧')
    expect(() =>
      inEnglish(() => {
        throw new Error('no')
      }),
    ).toThrow('no')
    expect(words.kit.thread.stuck.kicker).toBe('⟦Stúck⟧')
  })

  it('can be read of one locale, whatever is in use', () => {
    expect(wordsIn('en').kit.thread.stuck.kicker).toBe('Stuck')
    expect(wordsIn('pseudo').kit.thread.stuck.kicker).toBe('⟦Stúck⟧')
    expect(wordsIn('xx').kit.thread.stuck.kicker).toBe('Stuck')
    expect(wordsIn('toString').kit.thread.stuck.kicker).toBe('Stuck')
    expect(words.kit.thread.stuck.kicker).toBe('Stuck')
  })

  it('look up what they are given among their own keys, never among what every object has', () => {
    expect(words.errors.tool.tensed('Read the file', 'running')).toBe('Reading the file')
    expect(words.errors.tool.tensed('toString the file', 'running')).toBe('toString the file')
    expect(words.errors.tool.tensed('constructor', 'done')).toBe('constructor')
  })

  it('leave what a sentence was given as it is: an element stays an element', () => {
    setLocale('pseudo')
    const element = { $$typeof: Symbol.for('react.element'), props: { className: 'key' } }
    const [before, given] = words.app.settings.commandComposer.doing.ask.exact(element)
    expect(before).toBe('⟦Ásks yóú béfóré éxáctly ⟧')
    expect(given).toBe(element)
  })
})
