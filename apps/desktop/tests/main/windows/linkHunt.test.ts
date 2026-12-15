import { describe, expect, it } from 'vitest'

import { nextHome } from '../../../src/main/windows/linkHunt'

/* A link to a task is asked of each home's window in turn, until one has the task: this computer's first, then the others. */

const on = (home: string, shown = false) => ({ window: `window of ${home}`, home, shown })

describe('the next home to ask of a task a link names', () => {
  it('is a home not asked yet, one whose window shows before one parked', () => {
    const windows = [on('local'), on('home_a'), on('home_b', true)]
    expect(nextHome(windows, ['local'])?.home).toBe('home_b')
    expect(nextHome(windows, ['local', 'home_b'])?.home).toBe('home_a')
    expect(nextHome([on('local'), on('home_a')], ['local'])?.window).toBe('window of home_a')
  })

  it('is none once every home with a window was asked', () => {
    expect(nextHome([on('local'), on('home_a')], ['local', 'home_a'])).toBeUndefined()
    expect(nextHome([], [])).toBeUndefined()
  })
})
