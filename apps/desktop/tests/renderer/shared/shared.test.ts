import { isoAfter } from '@althar/testing'
import { act, renderHook } from '@testing-library/react'
import { Brand } from '@althar/ui/foundations'
import { describe, expect, it, vi } from 'vitest'

import { agentLineOf, brandOf, inLineWords, pinnedOf, signInCautionOf, signInWordsOf } from '../../../src/renderer/shared/models/agents'
import { knownModelName, standsFor, type Unfurl } from '@althar/contracts'
import {
  isSending,
  mergeItems,
  newestReads,
  queuedOf,
  queueShown,
  readingNow,
  sending,
  unsent,
  waiting,
} from '../../../src/renderer/shared/items/items'
import { keyOf, pastedIn } from '../../../src/renderer/shared/thread/pasted'
import { change, items } from '../../fixtures'
import { latestOf } from '../../../src/renderer/features/task/Outputs'
import { stepIndex, stepNames, trackFor } from '../../../src/renderer/shared/tasks/steps'
import { ago, clock, runningCalmly, took, tookBetween, useNow } from '../../../src/renderer/shared/words/time'

describe('agents', () => {
  it('draws each agent with its maker’s mark, when it has one', () => {
    expect(brandOf('claude-code')).toBe(Brand.Anthropic)
    expect(brandOf('codex')).toBe(Brand.OpenAI)
    expect(brandOf('opencode')).toBe(Brand.OpenCode)
    expect(brandOf('aider')).toBeUndefined()
  })

  it('says who makes an agent and its version, under its name', () => {
    expect(agentLineOf({ id: 'claude-code', version: '2.1.263' })).toBe('Anthropic · 2.1.263')
    expect(agentLineOf({ id: 'opencode', version: '1.18.31' })).toBe('1.18.31')
    expect(agentLineOf({ id: 'opencode', version: null })).toBeUndefined()
    // Antigravity has no version command: its maker alone.
    expect(agentLineOf({ id: 'antigravity', version: null })).toBe('Google')
  })

  it('signs Antigravity in with Google, saying first what Google’s terms put on it', () => {
    expect(brandOf('antigravity')).toBe(Brand.Antigravity)
    expect(signInWordsOf('antigravity')).toEqual({ plan: 'Google', host: 'accounts.google.com' })
    expect(signInCautionOf('antigravity')).toMatch(/Google’s terms may count signing in to Antigravity from another app as a breach/)
    expect(signInCautionOf('codex')).toBeUndefined()
  })

  it('signs an agent with no words of its own in with its account, on its sign-in page', () => {
    expect(signInWordsOf('aider')).toEqual({ plan: 'your account', host: 'the sign-in page' })
  })

  it('says a download of one version is that version, from its maker', () => {
    const download = { size: '115 MB', installing: false, pinned: '1.3.0' }
    expect(pinnedOf({ id: 'antigravity', name: 'Google Antigravity', download })).toEqual({ from: 'Google', version: '1.3.0' })
    // Its latest release on GitHub, or none: nothing pinned.
    expect(pinnedOf({ id: 'opencode', name: 'OpenCode', download: { ...download, pinned: null } })).toBeUndefined()
    expect(pinnedOf({ id: 'opencode', name: 'OpenCode', download: null })).toBeUndefined()
  })

  it('names one version from a maker Althar has no name for by the agent’s own', () => {
    const download = { size: '20 MB', installing: false, pinned: '0.4.0' }
    expect(pinnedOf({ id: 'aider', name: 'Aider', download })).toEqual({ from: 'Aider', version: '0.4.0' })
  })

  it('says where a task waits in its line: next, then 2nd, 3rd, 11th, 21st', () => {
    expect([1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 111].map(inLineWords)).toEqual([
      'Next in line',
      '2nd in line',
      '3rd in line',
      '4th in line',
      '11th in line',
      '12th in line',
      '13th in line',
      '21st in line',
      '22nd in line',
      '23rd in line',
      '111th in line',
    ])
  })
})

describe('models as people know them', () => {
  const claude = { id: 'claude-code', name: 'Claude Code' }
  it('puts back the family an agent leaves out', () => {
    expect(knownModelName(claude, { id: 'sonnet', name: 'Sonnet 5.5' })).toBe('Claude Sonnet 5.5')
    expect(knownModelName(claude, { id: 'x', name: 'Claude Opus 5' })).toBe('Claude Opus 5')
    expect(knownModelName({ id: 'codex', name: 'Codex' }, { id: 'gpt-6-astra', name: '6 Astra' })).toBe('GPT-6 Astra')
    expect(knownModelName({ id: 'opencode', name: 'OpenCode' }, { id: 'opencode-go/glm-5.3', name: 'OpenCode Go/GLM-5.3' })).toBe('GLM-5.3')
  })

  it('takes an agent’s own default for the model its line names', () => {
    const models = [
      { id: 'default', name: 'Default (recommended)', description: 'Opus 5.5' },
      { id: 'opus', name: 'Opus 5.5', description: 'For complex work' },
      { id: 'odd', name: 'Default', description: 'Nothing' },
    ]
    expect([standsFor(models, 'default'), standsFor(models, 'opus'), standsFor(models, 'odd'), standsFor(models, null)]).toEqual([
      'opus',
      'opus',
      null,
      null,
    ])
  })
})

describe('times', () => {
  const now = new Date('2026-09-29T12:00:00Z')
  it('says how long ago, then the date', () => {
    expect(ago('2026-09-29T11:59:30Z', now)).toBe('just now')
    expect(ago('2026-09-29T12:00:30Z', now)).toBe('just now')
    expect(ago('2026-09-29T11:56:00Z', now)).toBe('4m ago')
    expect(ago('2026-09-29T10:00:00Z', now)).toBe('2h ago')
    expect(ago('2026-09-20T10:00:00Z', now)).toMatch(/20/)
    expect(ago(new Date().toISOString())).toBe('just now')
  })

  it('says each day as the date says it, whichever time in it, and the next as the next', () => {
    const said = (iso: string) => new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
    const morning = '2026-09-20T09:00:00'
    const evening = '2026-09-20T21:00:00'
    expect(ago(morning, now)).toBe(said(morning))
    expect(ago(evening, now)).toBe(said(morning))
    expect(ago('2026-09-21T09:00:00', now)).toBe(said('2026-09-21T09:00:00'))
    expect(ago('not a time', now)).toBe('')
  })

  it('says how long something took', () => {
    expect(took('2026-09-29T12:00:00Z', '2026-09-29T12:00:12Z')).toBe('12s')
    expect(took('2026-09-29T12:00:00Z', '2026-09-29T12:03:05Z')).toBe('3m 5s')
    expect(took('2026-09-29T12:00:00Z', '2026-09-29T13:04:00Z')).toBe('1h 4m')
    expect(took('2026-09-29T12:00:00Z', '2026-09-29T11:00:00Z')).toBe('0s')
    expect(took('', '2026-09-29T11:00:00Z')).toBe('')
    // From instants already read, as a thread's rounds have them.
    expect(tookBetween(Date.parse('2026-09-29T12:00:00Z'), Date.parse('2026-09-29T12:03:05Z'))).toBe('3m 5s')
    expect(tookBetween(Number.NaN, 0)).toBe('')
  })

  it('says how long something has run calmly, for the board: no seconds counting up', () => {
    expect(runningCalmly('2026-09-29T12:00:00Z', '2026-09-29T12:00:03Z')).toBe('just now')
    expect(runningCalmly('2026-09-29T12:00:00Z', '2026-09-29T12:00:59Z')).toBe('just now')
    expect(runningCalmly('2026-09-29T12:00:00Z', '2026-09-29T12:06:30Z')).toBe('6m')
    expect(runningCalmly('2026-09-29T12:00:00Z', '2026-09-29T13:04:00Z')).toBe('1h 4m')
    expect(runningCalmly('', '2026-09-29T13:04:00Z')).toBe('')
  })
})

describe('reads that come back out of order', () => {
  it('publishes a head with only the newest of its buffered item reads', async () => {
    const newest = newestReads('head')
    const head = Promise.withResolvers<string>()
    const kept: Array<string> = []
    const fail = vi.fn()
    const reading = newest('head', head.promise, (value) => kept.push(value), fail)
    await newest('item', Promise.resolve('old'), (value) => kept.push(value), fail)
    await newest('item', Promise.resolve('new'), (value) => kept.push(value), fail)
    expect(kept).toEqual([])
    head.resolve('head')
    await reading
    expect(kept).toEqual(['head', 'new'])
    expect(fail).not.toHaveBeenCalled()
  })

  it('keeps items buffered when a head needs a new whole conversation or a read fails', async () => {
    const newest = newestReads('head')
    const first = Promise.withResolvers<string>()
    const fresh = Promise.withResolvers<string>()
    const kept: Array<string> = []
    const fail = vi.fn()
    let readingFresh: Promise<void> | undefined
    const reading = newest(
      'head',
      first.promise,
      () => {
        readingFresh = newest('head', fresh.promise, (value) => kept.push(value), fail)
      },
      fail,
    )
    await newest('item', Promise.resolve('item'), (value) => kept.push(value), fail)
    first.resolve('rewritten')
    await reading
    expect(kept).toEqual([])
    fresh.reject(new Error('The port closed'))
    await readingFresh
    expect(fail).toHaveBeenCalledOnce()
    expect(kept).toEqual([])
    await newest('head', Promise.resolve('reconnected'), (value) => kept.push(value), fail)
    expect(kept).toEqual(['reconnected', 'item'])
  })

  it('keep only the newest answer for each thing read', async () => {
    const newest = newestReads()
    const kept: Array<string> = []
    const failed: Array<unknown> = []
    let answerFirst: (value: string) => void = () => undefined
    const first = newest(
      'card',
      new Promise<string>((resolve) => (answerFirst = resolve)),
      (value) => kept.push(value),
      (e) => failed.push(e),
    )
    // A later read of the same card answers first; one of another thing is its own.
    await newest(
      'card',
      Promise.resolve('ready'),
      (value) => kept.push(value),
      (e) => failed.push(e),
    )
    await newest(
      'head',
      Promise.resolve('head'),
      (value) => kept.push(value),
      (e) => failed.push(e),
    )
    answerFirst('running')
    await first
    expect(kept).toEqual(['ready', 'head'])
    await newest(
      'card',
      Promise.reject(new Error('The port closed')),
      () => undefined,
      (e) => failed.push(e),
    )
    expect(failed).toHaveLength(1)
  })

  it('keeps from one read of several things, at once, those no read began after; behind a head under way, with it', async () => {
    const newest = newestReads('head')
    const kept: Array<ReadonlyArray<readonly [string, string]>> = []
    const keep = (values: ReadonlyMap<string, string>) => void kept.push([...values])
    const fail = vi.fn()
    const together = Promise.withResolvers<ReadonlyMap<string, string>>()
    const reading = newest.many(['a', 'b', 'c'], together.promise, keep, fail)
    // A later read of b alone answers first.
    await newest.many(['b'], Promise.resolve(new Map([['b', 'b2']])), keep, fail)
    together.resolve(
      new Map([
        ['a', 'a1'],
        ['b', 'b1'],
        ['c', 'c1'],
      ]),
    )
    await reading
    // One keep for what the first read still says: never the b the later one replaced.
    expect(kept).toEqual([
      [['b', 'b2']],
      [
        ['a', 'a1'],
        ['c', 'c1'],
      ],
    ])
    // Wholly overtaken, it keeps nothing.
    const overtaken = Promise.withResolvers<ReadonlyMap<string, string>>()
    const late = newest.many(['a'], overtaken.promise, keep, fail)
    await newest.many(['a'], Promise.resolve(new Map([['a', 'a3']])), keep, fail)
    overtaken.resolve(new Map([['a', 'a2']]))
    await late
    expect(kept.at(-1)).toEqual([['a', 'a3']])
    expect(kept).toHaveLength(3)
    // Behind a head under way, it waits, and shows with it.
    const head = Promise.withResolvers<string>()
    const heads: Array<string> = []
    const withHead = newest('head', head.promise, (value) => void heads.push(value), fail)
    await newest.many(['d'], Promise.resolve(new Map([['d', 'd1']])), keep, fail)
    expect(kept).toHaveLength(3)
    head.resolve('head')
    await withHead
    expect(heads).toEqual(['head'])
    expect(kept.at(-1)).toEqual([['d', 'd1']])
    // A read that fails says so.
    await newest.many(['e'], Promise.reject(new Error('The port closed')), keep, fail)
    expect(fail).toHaveBeenCalledOnce()
  })
})

describe('a clock', () => {
  it('says the time today, and the day as well otherwise', () => {
    const now = new Date('2026-10-03T12:00:00')
    const later = new Date('2026-10-03T15:40:00')
    expect(clock(later.toISOString(), now)).toBe(later.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }))
    const monday = new Date('2026-10-05T09:00:00')
    expect(clock(monday.toISOString(), now)).toBe(
      `${monday.toLocaleDateString(undefined, { weekday: 'short' })} ${monday.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })}`,
    )
    const november = new Date(isoAfter(48 * 86_400_000 - 3 * 3_600_000, +now))
    expect(clock(november.toISOString(), now)).toContain(november.toLocaleDateString(undefined, { day: 'numeric', month: 'short' }))
  })
})

describe('the time now', () => {
  it('moves on each second while it ticks, or as slowly as asked', () => {
    vi.useFakeTimers({ now: new Date('2026-10-03T12:00:00.000Z') })
    try {
      const seconds = renderHook(() => useNow(true))
      const minutes = renderHook(() => useNow(true, 60_000))
      const still = renderHook(() => useNow(false))
      act(() => {
        vi.advanceTimersByTime(30_000)
      })
      expect(seconds.result.current).toBe('2026-10-03T12:00:30.000Z')
      expect(minutes.result.current).toBe('2026-10-03T12:00:00.000Z')
      act(() => {
        vi.advanceTimersByTime(30_000)
      })
      expect(minutes.result.current).toBe('2026-10-03T12:01:00.000Z')
      expect(still.result.current).toBe('2026-10-03T12:00:00.000Z')
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('the one clock', () => {
  it('ticks once for every place that reads it at a pace, so they say the same time in the same frame', () => {
    vi.useFakeTimers({ now: new Date('2026-10-03T12:00:00.000Z') })
    try {
      const timers = vi.spyOn(globalThis, 'setInterval')
      const header = renderHook(() => useNow(true))
      const thread = renderHook(() => useNow(true))
      expect(timers).toHaveBeenCalledTimes(1)
      act(() => {
        vi.advanceTimersByTime(2_000)
      })
      expect(header.result.current).toBe('2026-10-03T12:00:02.000Z')
      expect(thread.result.current).toBe(header.result.current)
      // A place that stops keeps what it last said; the clock goes on for the other.
      thread.rerender()
      header.unmount()
      act(() => {
        vi.advanceTimersByTime(1_000)
      })
      expect(thread.result.current).toBe('2026-10-03T12:00:03.000Z')
      thread.unmount()
    } finally {
      vi.useRealTimers()
    }
  })

  it('says the time from now to a place that starts reading it, never earlier than it said before', () => {
    vi.useFakeTimers({ now: new Date('2026-10-03T12:00:00.000Z') })
    try {
      const home = renderHook(() => useNow(true, 60_000))
      act(() => {
        vi.advanceTimersByTime(30_000)
      })
      // Read a minute's pace half a minute after its last tick: from now, not from that tick.
      const later = renderHook(({ ticking }) => useNow(ticking, 60_000), { initialProps: { ticking: false } })
      expect(later.result.current).toBe('2026-10-03T12:00:30.000Z')
      later.rerender({ ticking: true })
      expect(later.result.current).toBe('2026-10-03T12:00:30.000Z')
      act(() => {
        vi.advanceTimersByTime(0)
      })
      expect(home.result.current).toBe('2026-10-03T12:00:30.000Z')
      home.unmount()
      later.unmount()
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('the time now, read at another pace', () => {
  it('never goes back as a place goes from each second to each minute', () => {
    vi.useFakeTimers({ now: new Date('2026-10-03T12:00:00.000Z') })
    try {
      const minutes = renderHook(() => useNow(true, 60_000))
      const thread = renderHook(({ every }) => useNow(true, every), { initialProps: { every: 1000 } })
      act(() => {
        vi.advanceTimersByTime(5_000)
      })
      expect(thread.result.current).toBe('2026-10-03T12:00:05.000Z')
      // Its turn over, it reads the minute's clock, which last said 12:00: it still says what it said, then moves on from now.
      thread.rerender({ every: 60_000 })
      expect(thread.result.current).toBe('2026-10-03T12:00:05.000Z')
      act(() => {
        vi.advanceTimersByTime(55_000)
      })
      expect(thread.result.current).toBe('2026-10-03T12:01:00.000Z')
      expect(minutes.result.current).toBe(thread.result.current)
      minutes.unmount()
      thread.unmount()
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('what the person sends', () => {
  it('shows at once as the window’s copy, after what is there, until the store’s copy of it arrives, or the send fails', () => {
    const held = [{ ...items.you('Add a retry'), id: 'already-held', sequence: 4 }]
    const first = sending(held, { text: 'Use the helper', queued: false, interrupting: false })
    expect(isSending(first.id)).toBe(true)
    expect(first.items.at(-1)).toMatchObject({
      kind: 'user_message',
      sequence: 4.5,
      content: { text: 'Use the helper' },
      input: { state: 'delivered' },
    })
    // Behind a turn running it waits its turn, or interrupts it.
    const second = sending(first.items, { text: 'Stop', queued: true, interrupting: true })
    expect(second.items.at(-1)).toMatchObject({ input: { state: 'queued', interrupting: true } })
    // The store's copy takes the place of the window's, by its words; another message leaves it.
    const stored = { ...items.you('Use the helper'), id: 'i5', sequence: 5 }
    const merged = mergeItems(second.items, [stored, { ...items.you('Something else'), id: 'i6', sequence: 6 }])
    expect(merged.map((item) => item.id)).toEqual([held[0]?.id, second.id, 'i5', 'i6'])
    expect(merged.some((item) => item.id === first.id)).toBe(false)
    // A send that failed takes its copy with it.
    expect(unsent(merged, second.id, 'Stop').some((item) => item.id === second.id)).toBe(false)
  })

  it('never asks Althar for a copy, and keeps copies straight when two say the same', () => {
    const queued = sending([{ ...items.you('Add a retry'), id: 'already-held', sequence: 4 }], {
      text: 'Retry',
      queued: true,
      interrupting: false,
    })
    expect(waiting(queued.items)).toEqual([])
    // Two the same: the store's copy of the second arrives first, then the first fails; one copy of each stays shown, and no more.
    const one = sending(queued.items, { text: 'Again', queued: false, interrupting: false })
    const two = sending(one.items, { text: 'Again', queued: false, interrupting: false })
    const stored = mergeItems(two.items, [{ ...items.you('Again'), id: 'i9', sequence: 9 }])
    const left = unsent(stored, one.id, 'Again')
    expect(left.filter((item) => item.kind === 'user_message' && item.content.text === 'Again').map((item) => item.id)).toEqual(['i9'])
    // An older page read in doesn't take the place of what is on its way.
    const older = mergeItems(two.items, [{ ...items.you('Again'), id: 'i1', sequence: 1 }])
    expect(older.some((item) => item.id === one.id)).toBe(true)
  })
})

describe('the composer queue', () => {
  it('shows what the person is sending in the queue with what waited before it', () => {
    const onItsWay = sending([{ ...items.you('Add a retry'), sequence: 4 }], {
      text: 'Retry',
      queued: true,
      interrupting: false,
    })
    expect(queuedOf(onItsWay.items, true).map((one) => one.text)).toEqual(['Retry'])
    const waited = { ...items.you('Also this'), id: 'i5', sequence: 5, input: { state: 'queued' as const, interrupting: false } }
    expect(queuedOf([...onItsWay.items, waited], true).map((one) => one.text)).toEqual(['Retry', 'Also this'])
  })

  it('shows behind a turn running, or with no agent to take what waits, including while the person is sending behind a running turn', () => {
    expect(queueShown({ turnRunning: true }, false)).toBe(true)
    expect(queueShown({ turnRunning: false }, false)).toBe(false)
    expect(queueShown(null, false)).toBe(true)
    expect(queueShown(null, true)).toBe(false)
    // Sending behind a running turn never puts the message in the thread.
    expect(queueShown({ turnRunning: true }, true)).toBe(true)
    // The runtime's accepting is enough, even when the cached turnRunning is stale.
    expect(queueShown({ turnRunning: false }, true, 'queued')).toBe(true)
    expect(queueShown({ turnRunning: false }, true, 'now')).toBe(false)
  })

  it('has what waits read now while the person sends, or the agent holds the thread or starts, but not behind a turn or a wait', () => {
    const idle = { turnRunning: false, held: true, state: 'active' }
    expect(readingNow(idle, false)).toBe(true)
    expect(readingNow({ ...idle, held: false, state: 'starting' }, false)).toBe(true)
    // The person's own send on its way starts an agent that isn't there, or one Althar no longer holds.
    expect(readingNow(null, true)).toBe(true)
    expect(readingNow({ ...idle, held: false }, true)).toBe(true)
    expect(readingNow(null, false)).toBe(false)
    expect(readingNow({ ...idle, held: false }, false)).toBe(false)
    // Behind a turn running it waits its turn; and where the task waits for a place, or its agent's usage, it waits too.
    expect(readingNow({ ...idle, turnRunning: true }, true)).toBe(false)
    expect(readingNow(idle, true, true)).toBe(false)
  })
})

describe('a task’s rounds of work after its plan (ADR-034)', () => {
  it('names its follow-up in place of Implement, and its track and step as they stand', () => {
    const steps = [
      { key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false },
      { key: 'review' as const, agentId: 'codex', model: null, skipped: false },
    ]
    expect(stepNames(steps)).toEqual(['Implement', 'Review'])
    expect(stepNames(steps, true)).toEqual(['Follow-up', 'Review'])
    expect(stepIndex(stepNames(steps, true), 'implement')).toBe(0)
    expect(stepIndex(stepNames(steps, true), 'settle')).toBe(1)
    expect(trackFor(steps, 'review', false, true).map((step) => step.label)).toEqual(['Follow-up', 'Review'])
  })

  it('has every step done, none on, while no agent is on it: its checks run, its commits push, or it merges', () => {
    const steps = [
      { key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false },
      { key: 'review' as const, agentId: 'codex', model: null, skipped: false },
    ]
    // Neither the step it was on, nor a step Althar or its code host does, is left as the one on.
    expect(trackFor(steps, 'checks_running', false).map((step) => step.state)).toEqual(['done', 'done'])
    expect(trackFor(steps, 'pushing', false).map((step) => step.state)).toEqual(['done', 'done'])
    expect(trackFor(steps, 'merge_queue', false).map((step) => step.state)).toEqual(['done', 'done'])
    expect(trackFor(steps, 'merging', false).map((step) => step.state)).toEqual(['done', 'done'])
    expect(trackFor(steps, 'publish', false).map((step) => step.state)).toEqual(['done', 'now'])
    // A checks round is a lead's work, so its last step stays on.
    expect(trackFor(steps, 'checks', false).map((step) => step.state)).toEqual(['done', 'now'])
  })

  it('shows its latest pull request in each repository, and the earlier ones newest first', () => {
    const first = change({ number: 1, state: 'merged', url: 'https://github.test/meridian/api/pull/1' })
    const second = change({ number: 2, state: 'closed', url: 'https://github.test/meridian/api/pull/2' })
    const third = change({ number: 3, state: 'open', url: 'https://github.test/meridian/api/pull/3' })
    expect(latestOf([first, second, third])).toEqual({ latest: [third], earlier: [second, first] })
    // With none open, the newest is the latest.
    expect(latestOf([first, second])).toEqual({ latest: [second], earlier: [first] })
    // In a task of several repositories, each has its own.
    const web = change({ number: 7, slug: 'web', url: 'https://github.test/meridian/web/pull/7' })
    expect(latestOf([first, web]).latest).toEqual([first, web])
  })
})

describe('links the person pasted', () => {
  // The tracker gives its own address, with the title's slug; the runtime keeps the one pasted.
  const issue: Unfurl = {
    kind: 'issue',
    product: 'linear',
    key: 'MER-231',
    title: 'Rate-limit refunds',
    url: 'https://linear.app/m/issue/MER-231/rate-limit-refunds',
    pasted: 'https://linear.app/m/issue/MER-231',
    status: { name: 'Todo', category: 'todo' },
    priority: null,
    container: null,
  }
  // Unfurled before the runtime kept what was pasted: known by its own address.
  const pull: Unfurl = {
    kind: 'change',
    product: 'github',
    key: 'PR #1206',
    title: 'Rate-limit charges',
    url: 'https://github.com/m/a/pull/1206',
    state: 'merged',
    repository: 'm/a',
  }

  it('are found where they were pasted, without the punctuation after them', () => {
    expect(pastedIn('Do https://linear.app/m/issue/MER-231, like https://github.com/m/a/pull/1206.', [issue, pull])).toEqual([
      'Do ',
      issue,
      ', like ',
      pull,
      '.',
    ])
    expect(pastedIn('https://github.com/m/a/pull/1206', [pull])).toEqual([pull])
  })

  it('are found each time they were pasted', () => {
    expect(pastedIn('https://linear.app/m/issue/MER-231 again https://linear.app/m/issue/MER-231', [issue])).toEqual([
      issue,
      ' again ',
      issue,
    ])
  })

  it('leave an address that didn’t unfurl as it was written, even one that starts like one that did', () => {
    const said = 'Not https://linear.app/m/issue/MER-2310 or https://example.com/x, nor this.'
    expect(pastedIn(said, [issue])).toEqual([said])
    expect(pastedIn('Nothing linked', [])).toEqual(['Nothing linked'])
  })

  it('read as their key, a pull request’s as its number', () => {
    expect(keyOf(issue)).toBe('MER-231')
    expect(keyOf(pull)).toBe('#1206')
  })
})
