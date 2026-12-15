import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { locale, setLocale } from '@althar/words'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { holds } from '../../../src/main/preferences/appPreferences'
import { languagesOffered, putLanguageInUse, savedLanguage } from '../../../src/main/preferences/language'

/* The language the words are in, as the main process chooses it while it starts and as the person changes it. */

const system = vi.hoisted(() => ({ languages: ['en-GB'] }))
vi.mock('electron', () => ({ app: { getPreferredSystemLanguages: () => system.languages } }))
vi.stubGlobal('__ALTHAR_TEST_HOOKS__', true)

afterEach(() => {
  setLocale('en')
  delete process.env.ALTHAR_LOCALE
  delete process.env.ALTHAR_OFFER_PSEUDO
})

const profileWith = (file?: string) => {
  const profile = mkdtempSync(join(tmpdir(), 'althar-language-'))
  if (file !== undefined) writeFileSync(join(profile, 'desktop.json'), file)
  return profile
}

describe('the app’s language', () => {
  it('is read from the profile at once, and follows the system where the profile says nothing it can read', () => {
    expect(savedLanguage(profileWith('{"language":"en"}'))).toBe('en')
    expect([savedLanguage(profileWith()), savedLanguage(profileWith('{')), savedLanguage(profileWith('null'))]).toEqual([
      'system',
      'system',
      'system',
    ])
  })

  it('is put in use from the setting and the system’s languages', () => {
    system.languages = ['de-DE']
    expect(putLanguageInUse('system')).toBe('en')
    expect(locale).toBe('en')
  })

  it('is the one a build with the tests’ hooks is told, over the setting', () => {
    process.env.ALTHAR_LOCALE = 'pseudo'
    expect(putLanguageInUse('system')).toBe('pseudo')
  })

  it('keeps `system`, a locale there is or the pseudo-locale, and nothing else', () => {
    expect([
      holds('language', 'system'),
      holds('language', 'en'),
      holds('language', 'pseudo'),
      holds('language', 'xx'),
      holds('language', 1),
    ]).toEqual([true, true, true, false, false])
  })

  it('offers the pseudo-locale only where a build with the tests’ hooks is asked to, and follows the system otherwise', () => {
    expect(languagesOffered()).toEqual(['en'])
    expect(putLanguageInUse('pseudo')).toBe('en')
    process.env.ALTHAR_OFFER_PSEUDO = '1'
    expect(languagesOffered()).toEqual(['en', 'pseudo'])
    expect(putLanguageInUse('pseudo')).toBe('pseudo')
    vi.stubGlobal('__ALTHAR_TEST_HOOKS__', false)
    expect(languagesOffered()).toEqual(['en'])
    expect(putLanguageInUse('pseudo')).toBe('en')
    vi.stubGlobal('__ALTHAR_TEST_HOOKS__', true)
  })
})
