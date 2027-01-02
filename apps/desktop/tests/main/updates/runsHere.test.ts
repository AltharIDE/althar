import type { UpdateInfo } from 'electron-updater'
import { describe, expect, it } from 'vitest'

import { isAtLeast, runsHere } from '../../../src/main/updates/runsHere'

const version = (said: object) => ({ version: '0.14.0', files: [], ...said }) as unknown as UpdateInfo

describe('a version the feed has', () => {
  it('is brought down only where its C library is no newer than this computer’s', () => {
    const needs = version({ minimumGlibc: '2.34' })
    expect(runsHere(needs, () => '2.31')).toBe(false)
    expect(runsHere(needs, () => '2.34')).toBe(true)
    expect(runsHere(needs, () => '2.39')).toBe(true)
  })

  it('is taken where it says nothing of one, or this computer has none', () => {
    expect(runsHere(version({}), () => '2.17')).toBe(true)
    expect(runsHere(version({ minimumGlibc: '2.34' }), () => undefined)).toBe(true)
  })

  it('is compared part by part, not as a number', () => {
    expect(isAtLeast('2.4', '2.34')).toBe(false)
    expect(isAtLeast('2.40', '2.34')).toBe(true)
    expect(isAtLeast('3.0', '2.34')).toBe(true)
    expect(isAtLeast('glibc', '2.34')).toBe(true)
  })
})
