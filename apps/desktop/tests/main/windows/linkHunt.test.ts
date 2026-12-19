import { describe, expect, it, vi } from 'vitest'

import { type WorkspaceWindow, HUNT_WAIT, linkHunts, nextWorkspace, type SavedWorkspace } from '../../../src/main/windows/linkHunt'

/* A link to a task is asked of each workspace in turn, until one has the task: this computer's first, then the others. */

const on = (workspace: string, shown = false): WorkspaceWindow<string> => ({ window: `window of ${workspace}`, workspace, shown })
const saving = (workspace: string): SavedWorkspace<string> => ({ workspace, open: () => `new window of ${workspace}` })

describe('the next workspace to ask of a task a link names', () => {
  it('is a workspace not asked yet, one whose window shows before one parked, a saved one with no window last', () => {
    const windows = [on('local'), on('workspace_a'), on('workspace_b', true)]
    const saved = [saving('workspace_a'), saving('workspace_c')]
    expect(nextWorkspace(windows, saved, ['local'])).toEqual({ workspace: 'workspace_b', window: 'window of workspace_b' })
    expect(nextWorkspace(windows, saved, ['local', 'workspace_b'])).toEqual({ workspace: 'workspace_a', window: 'window of workspace_a' })
    expect(nextWorkspace(windows, saved, ['local', 'workspace_b', 'workspace_a'])?.workspace).toBe('workspace_c')
  })

  it('is none once every workspace was asked, a saved workspace with a window not asked twice', () => {
    expect(nextWorkspace([on('local'), on('workspace_a')], [saving('workspace_a')], ['local', 'workspace_a'])).toBeUndefined()
    expect(nextWorkspace([], [], [])).toBeUndefined()
  })
})

const TASK = `task_${'a1'.repeat(16)}`
const PROJECT = `proj_${'0f'.repeat(16)}`
const LINK = { kind: 'task', task: TASK, project: PROJECT }

/** Stand-in windows and a clock: what main tells each, which it opens and closes, and what it says once none is left. */
const hunting = (windows: Array<WorkspaceWindow<string>>, saved: ReadonlyArray<SavedWorkspace<string>> = []) => {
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
          windows.push({ window, workspace: one.workspace, shown: false })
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

describe('a window whose workspace hasn’t the task a link names', () => {
  it('has the link passed to the next workspace’s window, with the workspaces asked so far', async () => {
    const { told, nowhere, hunts, tick } = hunting([on('local', true), on('workspace_a'), on('workspace_b')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(told).toEqual([['window of workspace_a', { tried: ['local'], unreached: false, unsearched: false, fresh: false }]])
    hunts.missed('window of workspace_a', 'workspace_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(told[1]).toEqual([
      'window of workspace_b',
      { tried: ['local', 'workspace_a'], unreached: false, unsearched: false, fresh: false },
    ])
    expect(nowhere).not.toHaveBeenCalled()
  })

  it('has this computer’s window told it is nowhere, once every workspace has been asked', async () => {
    const { told, nowhere, hunts, tick } = hunting([on('local', true), on('workspace_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of workspace_a', 'workspace_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(told).toEqual([])
    expect(nowhere).toHaveBeenCalledWith(LINK, {
      hunt,
      tried: ['local', 'workspace_a'],
      nowhere: true,
      unreached: false,
      unsearched: false,
    })
  })

  it('keeps that a workspace couldn’t say, and that a workspace couldn’t look a task up, to the end', async () => {
    const { nowhere, hunts, tick } = hunting([on('local', true)])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], true, true)
    await tick()
    expect(nowhere).toHaveBeenCalledWith(LINK, expect.objectContaining({ nowhere: true, unreached: true, unsearched: true }))
  })

  it('ignores what a page sends that isn’t a task’s link, or a list of workspaces', async () => {
    const { told, nowhere, hunts, tick } = hunting([on('local', true), on('workspace_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, 7, PROJECT, [], false, false)
    hunts.missed('window of local', 'local', hunt, TASK, 7, [], false, false)
    hunts.missed('window of local', 'local', hunt, 'task_short', PROJECT, [], false, false)
    hunts.missed('window of local', 'local', hunt, TASK, 'proj_short', [], false, false)
    hunts.missed('window of local', 'local', hunt, `${TASK}&x=1`, PROJECT, [], false, false)
    await tick()
    expect(told).toEqual([])
    expect(nowhere).not.toHaveBeenCalled()
    // A list that isn't of workspaces is as none asked but the sender's.
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [1, null, 'workspace_a'], false, 'yes')
    await tick()
    expect(told.map(([window]) => window)).toEqual([])
    expect(nowhere).toHaveBeenCalledOnce()
  })
})

describe('a saved workspace with no window open', () => {
  it('has a window opened on it, told the link once it has loaded, and closed again where it hasn’t the task', async () => {
    const { told, opened, closed, nowhere, hunts, tick } = hunting([on('local', true)], [saving('workspace_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(opened).toEqual(['new window of workspace_a'])
    expect(told).toEqual([['new window of workspace_a', { tried: ['local'], unreached: false, unsearched: false, fresh: true }]])
    hunts.missed('new window of workspace_a', 'workspace_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(closed).toHaveBeenCalledWith('new window of workspace_a')
    expect(nowhere).toHaveBeenCalledOnce()
  })

  it('has its window stay where it has the task, as it says so', async () => {
    const { closed, hunts, tick } = hunting([on('local', true)], [saving('workspace_a')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(hunts.found('new window of workspace_a', hunt)).toBe(true)
    expect(closed).not.toHaveBeenCalled()
  })
})

describe('a window that doesn’t answer', () => {
  it('is let go after a while, the next workspace asked, the hunt keeping that one couldn’t say', async () => {
    const { told, closed, timers, nowhere, hunts, tick } = hunting([on('local', true)], [saving('workspace_a'), saving('workspace_b')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    expect(timers.map((one) => one.ms)).toEqual([HUNT_WAIT])
    timers[0]!.then()
    await tick()
    expect(closed).toHaveBeenCalledWith('new window of workspace_a')
    expect(told[1]).toEqual([
      'new window of workspace_b',
      { tried: ['local', 'workspace_a'], unreached: true, unsearched: false, fresh: true },
    ])
    timers[1]!.then()
    await tick()
    expect(nowhere).toHaveBeenCalledWith(LINK, {
      hunt,
      tried: ['local', 'workspace_a', 'workspace_b'],
      nowhere: true,
      unreached: true,
      unsearched: false,
    })
  })

  it('is let go as it closes, and its answer after is no answer', async () => {
    const { told, closing, nowhere, hunts, tick } = hunting([on('local', true), on('workspace_a'), on('workspace_b')])
    const { hunt } = hunts.begin()
    hunts.missed('window of local', 'local', hunt, TASK, PROJECT, [], false, false)
    await tick()
    closing.get('window of workspace_a')!()
    await tick()
    expect(told.map(([window]) => window)).toEqual(['window of workspace_a', 'window of workspace_b'])
    expect(told[1]![1].unreached).toBe(true)
    // The window that closed isn't the one asked now.
    hunts.missed('window of workspace_a', 'workspace_a', hunt, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(told).toHaveLength(2)
    expect(nowhere).not.toHaveBeenCalled()
  })
})

describe('a look a newer link has replaced', () => {
  it('is let go: its windows’ answers move no window, and the newer link’s look is the one made', async () => {
    const { told, closed, nowhere, hunts, tick } = hunting([on('local', true)], [saving('workspace_a')])
    const first = hunts.begin().hunt
    hunts.missed('window of local', 'local', first, TASK, PROJECT, [], false, false)
    await tick()
    // A newer link begins while the first is waiting on workspace_a's new window.
    const second = hunts.begin().hunt
    expect(second).not.toBe(first)
    expect(closed).toHaveBeenCalledWith('new window of workspace_a')
    expect(hunts.found('new window of workspace_a', first)).toBe(false)
    hunts.missed('new window of workspace_a', 'workspace_a', first, TASK, PROJECT, ['local'], false, false)
    await tick()
    expect(nowhere).not.toHaveBeenCalled()
    expect(told).toHaveLength(1)
    // The newer link's own look goes on.
    expect(hunts.found('window of local', second)).toBe(true)
  })
})
