import { describe, expect, it } from 'vitest'

import { localeFor } from '../src/locale'

const known = ['en', 'zh-CN', 'pt-BR'] as const

describe('the locale a person gets', () => {
  it('is the one their setting names, whatever the system says', () => {
    expect(localeFor(known, 'en', 'zh-CN', ['en-GB'])).toBe('zh-CN')
  })

  it('follows the system, its most preferred language there are words for', () => {
    expect(localeFor(known, 'en', 'system', ['fr-FR', 'pt-BR', 'zh-CN'])).toBe('pt-BR')
    expect(localeFor(known, 'en', 'system', ['ZH-cn'])).toBe('zh-CN')
  })

  it('takes a system tag written the same way for a locale: its language and script', () => {
    expect(localeFor(known, 'en', 'system', ['zh-Hans-CN'])).toBe('zh-CN')
    expect(localeFor(known, 'en', 'system', ['zh-SG'])).toBe('zh-CN')
    expect(localeFor(known, 'en', 'system', ['en-US'])).toBe('en')
  })

  it('never takes one language written in another script', () => {
    expect(localeFor(known, 'en', 'system', ['zh-TW'])).toBe('en')
    expect(localeFor(known, 'en', 'system', ['zh-Hant'])).toBe('en')
  })

  it('is the fallback where the setting or a tag names nothing there is', () => {
    expect(localeFor(known, 'en', 'fr', [])).toBe('en')
    expect(localeFor(known, 'en', 'system', ['not a tag', ''])).toBe('en')
  })
})
