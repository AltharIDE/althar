import { describe, expect, it, vi } from 'vitest'

import { type HomeWindow, nextHome, passLinkOn } from '../../../src/main/windows/linkHunt'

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

const TASK = `task_${'a1'.repeat(16)}`
const PROJECT = `proj_${'0f'.repeat(16)}`
const LINK = { kind: 'task', task: TASK, project: PROJECT }

/** Stand-in windows: what main tells each, and which it brings forward (never one passed a link to). */
const hunting = (windows: ReadonlyArray<HomeWindow<string>>) => {
  const told: Array<[string, unknown]> = []
  const nowhere = vi.fn()
  return {
    told,
    nowhere,
    hunt: {
      windows: () => windows,
      nowhere,
      passOn: (window: string, link: unknown, hunt: unknown) => told.push([window, { link, hunt }]),
    },
  }
}

describe('a window whose home hasn’t the task a link names', () => {
  it('has the link passed to the next home’s window, with the homes asked so far', () => {
    const { told, nowhere, hunt } = hunting([on('local', true), on('home_a'), on('home_b')])
    passLinkOn(hunt, 'local', TASK, PROJECT, [], false)
    expect(told).toEqual([['window of home_a', { link: LINK, hunt: { tried: ['local'], nowhere: false, unreached: false } }]])
    // The next, asked by the window of home_a.
    passLinkOn(hunt, 'home_a', TASK, PROJECT, ['local'], false)
    expect(told[1]).toEqual(['window of home_b', { link: LINK, hunt: { tried: ['local', 'home_a'], nowhere: false, unreached: false } }])
    expect(nowhere).not.toHaveBeenCalled()
  })

  it('has this computer’s window told it is nowhere, once every home’s window has been asked', () => {
    const { told, nowhere, hunt } = hunting([on('local', true), on('home_a')])
    passLinkOn(hunt, 'home_a', TASK, PROJECT, ['local'], false)
    expect(told).toEqual([])
    expect(nowhere).toHaveBeenCalledOnce()
    expect(nowhere).toHaveBeenCalledWith(LINK, { tried: ['local', 'home_a'], nowhere: true, unreached: false })
  })

  it('keeps that a home couldn’t say, to the end', () => {
    const { nowhere, hunt } = hunting([on('local', true)])
    passLinkOn(hunt, 'local', TASK, PROJECT, [], true)
    expect(nowhere).toHaveBeenCalledWith(LINK, { tried: ['local'], nowhere: true, unreached: true })
  })

  it('has a home with no window left out, since none can be asked', () => {
    const { nowhere, told, hunt } = hunting([on('local', true)])
    passLinkOn(hunt, 'local', TASK, null, [], false)
    expect(told).toEqual([])
    expect(nowhere).toHaveBeenCalledWith({ kind: 'task', task: TASK, project: null }, expect.objectContaining({ nowhere: true }))
  })

  it('ignores what a page sends that isn’t a task’s link, or a list of homes', () => {
    const { told, nowhere, hunt } = hunting([on('local', true), on('home_a')])
    passLinkOn(hunt, 'local', 7, PROJECT, [], false)
    passLinkOn(hunt, 'local', TASK, 7, [], false)
    passLinkOn(hunt, 'local', 'task_short', PROJECT, [], false)
    passLinkOn(hunt, 'local', TASK, 'proj_short', [], false)
    passLinkOn(hunt, 'local', `${TASK}&x=1`, PROJECT, [], false)
    expect(told).toEqual([])
    expect(nowhere).not.toHaveBeenCalled()
    // A list that isn't of homes is as none asked but the sender's.
    passLinkOn(hunt, 'local', TASK, PROJECT, 'home_a', 'yes')
    passLinkOn(hunt, 'local', TASK, PROJECT, [1, null, 'home_a'], false)
    expect(told.map(([window]) => window)).toEqual(['window of home_a'])
    expect(nowhere).toHaveBeenCalledOnce()
  })
})
