import { describe, expect, it } from 'vitest'

import { idle, isQuitAnswer, lastClosedDoes, workIn } from '../../../src/main/quit/quitWork'

/* What Quit would stop, as the runtime counts it and the main process checks it. */

describe('work', () => {
  it('is read from whole counts, and from nothing else', () => {
    expect(workIn({ leads: 3, reviews: 1, runs: 0, left: 2, terminals: 1 })).toEqual({
      leads: 3,
      reviews: 1,
      runs: 0,
      left: 2,
      terminals: 1,
    })
    expect(workIn(null)).toBeNull()
    expect(workIn('3 leads')).toBeNull()
    expect(workIn({ leads: 1, reviews: 0, runs: 0 })).toBeNull()
    expect(workIn({ leads: 1, reviews: 0, runs: 0, left: 0 })).toBeNull()
    expect(workIn({ leads: -1, reviews: 0, runs: 0, left: 0, terminals: 0 })).toBeNull()
    expect(workIn({ leads: 1.5, reviews: 0, runs: 0, left: 0, terminals: 0 })).toBeNull()
    expect(workIn({ leads: '1', reviews: 0, runs: 0, left: 0, terminals: 0 })).toBeNull()
  })

  it('is idle only when nothing would stop', () => {
    expect(idle({ leads: 0, reviews: 0, runs: 0, left: 0, terminals: 0 })).toBe(true)
    for (const busy of [{ leads: 1 }, { reviews: 1 }, { runs: 1 }, { left: 1 }, { terminals: 1 }])
      expect(idle({ leads: 0, reviews: 0, runs: 0, left: 0, terminals: 0, ...busy })).toBe(false)
  })

  it('takes only the three answers', () => {
    expect([true, 'quit', 'background', 'cancel', 'now', undefined].map(isQuitAnswer)).toEqual([false, true, true, true, false, false])
  })
})

describe('closing the last window', () => {
  it('leaves Althar working on a Mac, whatever else is so', () => {
    for (const tray of [true, false]) for (const keepingOn of [true, false]) expect(lastClosedDoes('darwin', tray, keepingOn)).toBe('stay')
  })

  it('leaves it in the tray on Windows and Linux, where the system shows one', () => {
    for (const platform of ['win32', 'linux'] as const) {
      expect(lastClosedDoes(platform, true, false)).toBe('tray')
      expect(lastClosedDoes(platform, true, true)).toBe('tray')
    }
  })

  it('quits where there is no tray, unless the person chose to keep working in the background', () => {
    expect(lastClosedDoes('linux', false, false)).toBe('quit')
    expect(lastClosedDoes('win32', false, false)).toBe('quit')
    expect(lastClosedDoes('linux', false, true)).toBe('stay')
  })
})
