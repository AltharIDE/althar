import { describe, expect, it, vi } from 'vitest'

import { type HomeWindow, HUNT_WAIT, linkHunts, nextHome, type SavedHome } from '../../../src/main/windows/linkHunt'

/* A link to a task is asked of each home in turn, until one has the task: this computer's first, then the others. */

const on = (home: string, shown = false): HomeWindow<string> => ({ window: `window of ${home}`, home, shown })
const saving = (home: string): SavedHome<string> => ({ home, open: () => `new window of ${home}` })

describe('the next home to ask of a task a link names', () => {
  it('is a home not asked yet, one whose window shows before one parked, a saved one with no window last', () => {
    const windows = [on('local'), on('home_a'), on('home_b', true)]
    const saved = [saving('home_a'), saving('home_c')]
    expect(nextHome(windows, saved, ['local'])).toEqual({ home: 'home_b', window: 'window of home_b' })
    expect(nextHome(windows, saved, ['local', 'home_b'])).toEqual({ home: 'home_a', window: 'window of home_a' })
    expect(nextHome(windows, saved, ['local', 'home_b', 'home_a'])?.home).toBe('home_c')
  })

  it('is none once every home was asked, a saved home with a window not asked twice', () => {
    expect(nextHome([on('local'), on('home_a')], [saving('home_a')], ['local', 'home_a'])).toBeUndefined()
    expect(nextHome([], [], [])).toBeUndefined()
  })
})

const TASK = `task_${'a1'.repeat(16)}`
const PROJECT = `proj_${'0f'.repeat(16)}`
const LINK = { kind: 'task', task: TASK, project: PROJECT }

/** Stand-in windows and a clock: what main tells each, which it opens and closes, and what it says once none is left. */
const hunting = (windows: Array<HomeWindow<string>>, saved: ReadonlyArray<SavedHome<string>> = []) => {
  const told: Array<[string, { tried: ReadonlyArray<string>; unreached: boolean; unsearched: boolean; fresh: boolean }]> = []
  const nowhere = vi.fn()
  const closed = vi.fn()
  const closing = new Map<string, () => void>()
  const timers: Array<{ ms: number; then: () => void; live: boolean }> = []
  const opened: string[] = []
  const hunts = linkHunts<string>({
    windows: () => windows,
    saved: async () =>
      saved.map((one) => ({
        ...one,
        open: () => {
          const window = one.open()
          opened.push(window)
          windows.push({ window, home: one.home, shown: false })
          return window
        },
      })),
    tell: (window, _link, hunt, fresh) =>
      told.push([window, { tried: hunt.tried, unreached: hunt.unreached, unsearched: hunt.unsearched, fresh }]),
    nowhere,
    closing: (window, then) => {
      closing.set(window, then)
      return () => void closing.delete(window)
    },
    close: closed,
    later: (ms, then) => {
      const timer = { ms, then, live: true }
      timers.push(timer)
      return () => void (timer.live = false)
    },
  })
  const tick = async () => {
    for (let n = 0; n < 5; n += 1) await Promise.resolve()
  }
  return { told, nowhere, closed, closing, timers, opened, hunts, tick }
}

describe('a window whose home hasn’t the task a link names', () => {
  it('has the link passed to the next home’s window, with the homes asked so far', async () => {
    const { told, nowhere, hunts, tick } = hunting([on('local', true), on('home_a'), on('home_b')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(told).toEqual([['window of home_a', { tried: ['local'], unreached: false, unsearched: false, fresh: false }]])
    hunts.missed('window of home_a', 'home_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(told[1]).toEqual(['window of home_b', { tried: ['local', 'home_a'], unreached: false, unsearched: false, fresh: false }])
    expect(nowhere).not.toHaveBeenCalled()
  })

  it('has this computer’s window told it is nowhere, once every home has been asked', async () => {
    const { told, nowhere, hunts, tick } = hunting([on('local', true), on('home_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of home_a', 'home_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(told).toEqual([])
    expect(nowhere).toHaveBeenCalledWith(LINK, { hunt, tried: ['local', 'home_a'], nowhere: true, unreached: false, unsearched: false })
  })

  it('keeps that a home couldn’t say, and that a home couldn’t look a task up, to the end', async () => {
    const { nowhere, hunts, tick } = hunting([on('local', true)])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], true, true)
    await tick()
    expect(nowhere).toHaveBeenCalledWith(LINK, expect.objectContaining({ nowhere: true, unreached: true, unsearched: true }))
  })

  it('ignores what a page sends that isn’t a task’s link, or a list of homes', async () => {
    const { told, nowhere, hunts, tick } = hunting([on('local', true), on('home_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, 7, PROJECT, [], false, false)
    hunts.missed('window of local', 'local', hunt, TASK, 7, [], false, false)
    hunts.missed('window of local', 'local', hunt, 'task_short', PROJECT, [], false, false)
    hunts.missed('window of local', 'local', hunt, TASK, 'proj_short', [], false, false)
    hunts.missed('window of local', 'local', hunt, `${TASK}&x=1`, PROJECT, [], false, false)
    await tick()
    expect(told).toEqual([])
    expect(nowhere).not.toHaveBeenCalled()
    // A list that isn't of homes is as none asked but the sender's.
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [1, null, 'home_a'], false, 'yes')
    await tick()
    expect(told.map(([window]) => window)).toEqual([])
    expect(nowhere).toHaveBeenCalledOnce()
  })
})

describe('a saved home with no window open', () => {
  it('has a window opened on it, told the link once it has loaded, and closed again where it hasn’t the task', async () => {
    const { told, opened, closed, nowhere, hunts, tick } = hunting([on('local', true)], [saving('home_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(opened).toEqual(['new window of home_a'])
    expect(told).toEqual([['new window of home_a', { tried: ['local'], unreached: false, unsearched: false, fresh: true }]])
    hunts.missed('new window of home_a', 'home_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(closed).toHaveBeenCalledWith('new window of home_a')
    expect(nowhere).toHaveBeenCalledOnce()
  })

  it('has its window stay where it has the task, as it says so', async () => {
    const { closed, hunts, tick } = hunting([on('local', true)], [saving('home_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(hunts.found('new window of home_a', hunt)).toBe(true)
    expect(closed).not.toHaveBeenCalled()
  })
})

describe('a window that doesn’t answer', () => {
  it('is let go after a while, the next home asked, the hunt keeping that one couldn’t say', async () => {
    const { told, closed, timers, nowhere, hunts, tick } = hunting([on('local', true)], [saving('home_a'), saving('home_b')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(timers.map((one) => one.ms)).toEqual([HUNT_WAIT])
    timers[0]!.then()
    await tick()
    expect(closed).toHaveBeenCalledWith('new window of home_a')
    expect(told[1]).toEqual(['new window of home_b', { tried: ['local', 'home_a'], unreached: true, unsearched: false, fresh: true }])
    timers[1]!.then()
    await tick()
    expect(nowhere).toHaveBeenCalledWith(LINK, {
      hunt,
      tried: ['local', 'home_a', 'home_b'],
      nowhere: true,
      unreached: true,
      unsearched: false,
    })
  })

  it('is let go as it closes, and its answer after is no answer', async () => {
    const { told, closing, nowhere, hunts, tick } = hunting([on('local', true), on('home_a'), on('home_b')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    closing.get('window of home_a')!()
    await tick()
    expect(told.map(([window]) => window)).toEqual(['window of home_a', 'window of home_b'])
    expect(told[1]![1].unreached).toBe(true)
    // The window that closed isn't the one asked now.
    hunts.missed('window of home_a', 'home_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(told).toHaveLength(2)
    expect(nowhere).not.toHaveBeenCalled()
  })
})

describe('a look a newer link has replaced', () => {
  it('is let go: its windows’ answers move no window, and the newer link’s look is the one made', async () => {
    const { told, closed, nowhere, hunts, tick } = hunting([on('local', true)], [saving('home_a')])
    const first = hunts.begin().hunt
    hunts.missed('window of local', 'local', first, TASK, PROJECT, [], false, false)
    await tick()
    // A newer link begins while the first is waiting on home_a's new window.
    const second = hunts.begin().hunt
    expect(second).not.toBe(first)
    expect(closed).toHaveBeenCalledWith('new window of home_a')
    expect(hunts.found('new window of home_a', first)).toBe(false)
    hunts.missed('new window of home_a', 'home_a', first, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(nowhere).not.toHaveBeenCalled()
    expect(told).toHaveLength(1)
    // The newer link's own look goes on.
    expect(hunts.found('window of local', second)).toBe(true)
  })
})
