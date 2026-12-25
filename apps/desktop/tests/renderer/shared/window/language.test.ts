import { locale, setLocale } from '@althar/words'
import { afterEach, describe, expect, it, vi } from 'vitest'

/* The window's side of the language: what main chose, put in use as the entry loads, before anything draws. */

const load = async (language?: string) => {
  vi.resetModules()
  vi.stubGlobal('althar', language === undefined ? {} : { language: () => language })
  const words = await import('@althar/words')
  await import('../../../../src/renderer/shared/window/language')
  return words
}

afterEach(() => {
  vi.unstubAllGlobals()
  setLocale('en')
  document.documentElement.lang = ''
})

describe('the window’s language', () => {
  it('is what the main process chose', async () => {
    const words = await load('pseudo')
    expect(words.locale).toBe('pseudo')
    expect(document.documentElement.lang).toBe('en')
  })

  it('is English where nothing says', async () => {
    const words = await load()
    expect(words.locale).toBe('en')
    expect(locale).toBe('en')
    expect(document.documentElement.lang).toBe('en')
  })
})
