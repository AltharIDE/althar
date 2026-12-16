import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { ThreadItem } from '@althar/contracts'

import { foldLines, type LinesBlock, summaryOf } from '../../../../../src/renderer/shared/thread/lines/foldLines'
import { roundsOf } from '../../../../../src/renderer/shared/thread/rounds'
import { blocksOf } from '../../../../../src/renderer/shared/thread/thread'
import { ThreadBlocks } from '../../../../../src/renderer/shared/thread/ThreadBlocks'
import { holdsItem } from '../../../../../src/renderer/shared/thread/virtual'
import { fakeClient, items } from '../../../../fixtures'
import { withServices } from '../../../../render'

/*
 * What Althar did between two messages, as one quiet line: what folds, in
 * which words, and above all what doesn't. The sentences are the runtime's,
 * as it writes them (connections/errands/errandNotes.ts,
 * coordinator/mergeLine.ts, workflow/conflicts/changeConflicts.ts).
 */

type Notice = Extract<ThreadItem, { kind: 'notice' }>['content']
const said = (title: string, more: Partial<Notice> = {}) => items.notice({ source: 'runtime', title, ...more }, null)

const kept = (number: number) => said(`Kept your errand: merge #${number} once its checks pass`, { details: 'You said: “Merge it.”' })
const queued = (number: number) =>
  said(
    `PR #${number} is in main’s merge queue at 4dcbd5e: GitHub merges it once the queue’s checks pass, and it is done once a read shows it.`,
    { links: [{ label: `#${number}`, url: `https://github.com/kestrel/api/pull/${number}` }] },
  )
const merged = (...numbers: ReadonlyArray<number>) =>
  items.mergeLine({
    rows: numbers.map((number) => ({
      number,
      title: 'A change',
      url: `https://github.com/kestrel/api/pull/${number}`,
      state: 'merged' as const,
    })),
  })
const compacted = (status: 'in_progress' | 'completed' | 'failed', more: Partial<Notice> = {}) =>
  said('Context compacted.', { role: 'compacted', compaction: { status, summary: 'We were on the retry.' }, ...more })
const lost = () => said('Lost the connection to Anthropic.', { description: 'No HTTP response.' })
const back = () => said('The connection is back.')
type Arrival = Extract<ThreadItem, { kind: 'arrival' }>['content']
const API = 'https://github.com/kestrel/api/pull/12'
const WEB = 'https://github.com/kestrel/web/pull/12'
const checks = (failing: ReadonlyArray<string>, more: Partial<Arrival> = {}) =>
  items.arrival({ kind: 'checks', from: null, text: null, url: API, passed: 2, failed: failing.length, failing: [...failing], ...more })
/** A compaction that failed, with why, in its agent's words. */
const failedFor = (error: string) => compacted('failed', { compaction: { status: 'failed', error } })

const chat = (thread: ReadonlyArray<ThreadItem>) =>
  foldLines(
    blocksOf({ items: thread, turnRunning: false, worktree: null }, new Map(), () => 'just now'),
    thread,
  )
const task = (thread: ReadonlyArray<ThreadItem>, waiting: string | null = null) =>
  foldLines(
    roundsOf({ items: thread, turnRunning: false, worktree: null }, new Map(), () => 'just now'),
    thread,
    waiting,
  )
const linesIn = (blocks: ReadonlyArray<{ readonly kind: string }>) => blocks.filter((block): block is LinesBlock => block.kind === 'lines')
/** What each line of a thread says, and the kind of every other block. */
const reads = (blocks: ReadonlyArray<{ readonly kind: string }>) =>
  blocks.map((block) => (block.kind === 'lines' ? summaryOf(block as LinesBlock) : block.kind))

describe('what stands between two messages', () => {
  it('is one line, in the order it happened, the same in the coordinator’s chat and a task’s thread', () => {
    const thread = [
      items.says('They go in one after the other.'),
      merged(1571, 1572),
      kept(1571),
      compacted('completed'),
      items.says('In.'),
    ]
    const line = 'Kept an errand, compacted the context, merged #1571 and #1572'
    expect(reads(chat(thread))).toEqual(['turn', line, 'turn'])
    expect(reads(task(thread))).toEqual(['round', line, 'round'])
  })

  it('says each thing once, with all it was done to, and leaves out what a later one made old news', () => {
    expect(reads(chat([kept(1), kept(2), queued(1), queued(2)]))).toEqual(['Kept 2 errands, queued #1 and #2'])
    expect(reads(chat([queued(1), queued(2), merged(1)]))).toEqual(['Queued #2, merged #1'])
    // Another repository's #12 being merged says nothing of this one's.
    const elsewhere = items.arrival({ kind: 'merged', from: null, text: null, url: WEB })
    expect(reads(task([checks([]), elsewhere]))).toEqual(['Checks passed on #12, merged #12'])
    expect(reads(task([lost(), back()]))).toEqual(['Reconnected'])
    // Each is still a row of what it opens to.
    expect(linesIn(task([lost(), back()]))[0]?.lines.map((line) => line.act)).toEqual(['lost', 'reconnected'])
  })

  it('reads what the runtime says of a release, a conflict and the checks its lead has', () => {
    const released = [
      said('Pushed tag v0.12.0 to origin.'),
      said('Approved release for kestrel on v0.12.0: it goes on now.'),
      said('Published v0.12.0. Everyone who can see the repository has it now, and its updaters find it. Errand done'),
    ]
    expect(reads(chat(released))).toEqual(['Pushed v0.12.0, approved the run on v0.12.0, published v0.12.0'])
    const conflict = said('PR #12 conflicts with main, in src/a.ts.', { description: 'The lead is resolving it.' })
    expect(reads(task([conflict]))).toEqual(['Hit a conflict on #12'])
    expect(reads(task([conflict, said('The lead resolved the conflict with main, and pushed the merge to PR #12.')]))).toEqual([
      'Resolved the conflict',
    ])
    expect(reads(task([said('2 checks failed on PR #12.', { description: 'The lead is fixing them.' })]))).toEqual([
      'Gave the failed checks to the lead',
    ])
  })

  it('keeps its id as more happens, so it stays open under the person', () => {
    const first = kept(1)
    const more = [first, queued(1)]
    expect(chat([first])[0]?.id).toBe(chat(more)[0]?.id)
    // A merge is said last, and still names the line it began.
    const card = merged(1)
    expect(chat([card, ...more])[0]?.id).toBe(chat([card])[0]?.id)
  })

  it('is found by any of what it holds', () => {
    const second = queued(1)
    expect(holdsItem(chat([kept(1), second])[0], second.id)).toBe(true)
  })
})

describe('what stays in the open', () => {
  it.each([
    ['a warning', said('PR #12 came back from main’s merge queue: 2 checks failed.', { severity: 'warning' })],
    ['an errand on hold', said('Errand on hold: merge #12 — there was a new objection. Say go ahead to continue.')],
    ['an errand that waits on the person', said('Errand waits on you: publish v0.9.0 — its run waits for you. Press it on GitHub.')],
    ['a step that didn’t go through', said('Couldn’t do this: merge #12 — failed: a review is required')],
    ['a conflict no lead has', said('PR #12 conflicts with main.', { description: 'Resolve it from its card.' })],
    ['a resolved conflict that wasn’t pushed', said('The lead resolved the conflict with main.', { description: 'Not pushed to PR #12.' })],
    ['a task its lead started', said('Started “Docs”', { task: { taskId: 't2', slug: 'docs', title: 'Docs', threadId: 'th2' } })],
    ['a sentence it doesn’t know', said('Something the runtime learned to say since.')],
  ])('%s', (_what, item) => {
    const between = [kept(1), item, kept(2)]
    expect(reads(chat(between))).toEqual(['Kept an errand', 'divider', 'Kept an errand'])
    expect(reads(task(between))).toEqual(['Kept an errand', 'althar', 'Kept an errand'])
  })

  it('a comment, a review and a setting the person is asked about', () => {
    const asked = items.setting({ state: 'asked' })
    expect(reads(chat([items.arrival(), items.arrival({ kind: 'review', verdict: 'approved' }), asked]))).toEqual([
      'arrival',
      'arrival',
      'setting',
    ])
  })

  it('failed checks, until they pass before the next message', () => {
    expect(reads(task([checks(['test']), kept(1)]))).toEqual(['arrival', 'Kept an errand'])
    expect(reads(task([checks(['test']), checks([]), kept(1)]))).toEqual(['Checks passed on #12, kept an errand'])
    expect(reads(task([checks(['test']), items.says('Fixed.'), checks([])]))).toEqual(['arrival', 'round', 'Checks passed on #12'])
  })

  it('failed checks, whatever another repository’s pull request of the same number did', () => {
    expect(reads(task([checks(['test']), checks([], { url: WEB })]))).toEqual(['arrival', 'Checks passed on #12'])
    expect(reads(task([checks(['test']), checks([], { url: WEB }), checks([])]))).toEqual(['Checks passed on #12'])
    // Whose they are isn't known: they stay.
    expect(reads(task([checks(['test'], { url: null }), checks([])]))).toEqual(['arrival', 'Checks passed on #12'])
    expect(reads(task([checks(['test']), checks([], { url: null })]))).toEqual(['arrival', 'Checks passed on #12'])
  })

  it('a compaction that failed, until one goes through', () => {
    expect(reads(task([failedFor('The context is too long.'), compacted('completed')]))).toEqual(['Compacted the context'])
    expect(reads(task([failedFor('The context is too long.'), compacted('in_progress')]))).toEqual(['compacted', ''])
  })

  it.each([
    ['as the connection was lost', 'API Error: Unable to connect to API', 'The connection is back.'],
    [
      'for the context itself, naming the connection',
      'The context is too long. Check your connection and try again.',
      'The connection is back.',
    ],
    ['as something here stopped it', 'API Error: Unable to connect to API', 'What stopped it is gone: carrying on.'],
  ])('a compaction that failed %s, whatever came back since', (_why, error, gone) => {
    const [first, second, ...rest] = reads(task([lost(), failedFor(error), said(gone)]))
    expect(first).toBe('compacted')
    // The connection lost and back is one line still, after it.
    expect(second).toMatch(/^(Reconnected|Carried on)$/)
    expect(rest).toEqual([])
  })

  it('a compaction that failed, though another task’s lead compacted', () => {
    const other = said('Compacted the context of “Docs”')
    expect(reads(chat([failedFor('The context is too long.'), other]))).toEqual(['compacted', 'divider'])
  })

  it('one change to a setting alone, with its Undo; among others, a row that has it', () => {
    expect(reads(chat([items.setting()]))).toEqual(['setting'])
    expect(reads(chat([items.setting(), kept(1)]))).toEqual(['Changed Review rounds, kept an errand'])
  })
})

describe('what goes on now', () => {
  it('is the context compacting, at the line’s end', () => {
    const [line] = linesIn(chat([queued(1), compacted('in_progress')]))
    expect(line).toMatchObject({ now: 'Compacting the context' })
    expect(line === undefined ? '' : summaryOf(line)).toBe('Queued #1')
  })

  it('is what a held task waits for, only where its last lines led to it', () => {
    const waits = 'Waiting for the connection'
    expect(linesIn(task([lost()], waits))[0]?.now).toBe(waits)
    expect(linesIn(task([lost(), back()]))[0]?.now).toBeNull()
    expect(linesIn(task([lost(), items.says('On.')], waits))[0]?.now).toBeNull()
    expect(linesIn(task([kept(1)], waits))[0]?.now).toBeNull()
    // Said after a compaction that failed meanwhile, too.
    expect(linesIn(task([lost(), failedFor('Unable to connect')], waits))[0]?.now).toBe(waits)
  })
})

describe('a line, drawn', () => {
  const show = (thread: ReadonlyArray<ThreadItem>, calls: Parameters<typeof fakeClient>[0] = {}) => {
    const { client } = fakeClient(calls)
    withServices(<ThreadBlocks blocks={chat(thread)} threadId="th1" />, client)
  }

  it('opens to a row for each thing, and each row to the whole of it', async () => {
    show([kept(1), queued(1), compacted('completed', { description: '412k → 38k tokens' })])
    await userEvent.click(screen.getByRole('button', { name: 'Kept an errand, queued #1, compacted the context' }))
    const rows = screen.getAllByRole('listitem')
    expect(rows).toHaveLength(3)
    await userEvent.click(within(rows[1]!).getByRole('button', { name: /^Queued #1/ }))
    expect(within(rows[1]!).getByRole('link', { name: '#1' }).getAttribute('href')).toBe('https://github.com/kestrel/api/pull/1')
    await userEvent.click(within(rows[2]!).getByRole('button', { name: /^Compacted the context · 412k → 38k tokens/ }))
    expect(within(rows[2]!).getByText('We were on the retry.')).toBeTruthy()
  })

  it('opens a compaction that failed to why, in the agent’s words', async () => {
    const error = 'Error during compaction: API Error: Unable to connect to API'
    show([failedFor(error), compacted('completed')])
    await userEvent.click(screen.getByRole('button', { name: 'Compacted the context' }))
    await userEvent.click(screen.getByRole('button', { name: /^Couldn’t compact the context(?!,)/ }))
    expect(screen.getByText(error)).toBeTruthy()
  })

  it('says the same news once, as it last came, with how often', async () => {
    const first = checks([])
    const last = { ...checks([], { optional: ['e2e (windows)'] }), createdAt: '2026-12-16T21:07:00.000Z' }
    const [line] = linesIn(task([first, last]))
    expect(line?.lines).toMatchObject([{ id: first.id, at: last.createdAt, times: 2 }])
    show([first, last, kept(1)])
    await userEvent.click(screen.getByRole('button', { name: 'Checks passed on #12, kept an errand' }))
    const [row] = screen.getAllByRole('listitem')
    expect(row?.querySelector('time')?.dateTime).toBe(last.createdAt)
    await userEvent.click(within(row!).getByRole('button', { name: /^Checks passed on #12 · 2×/ }))
    expect(within(row!).getByText(/e2e \(windows\)/)).toBeTruthy()
  })

  it('opens one thing alone to the whole of it, with no list of one', async () => {
    show([kept(1)])
    await userEvent.click(screen.getByRole('button', { name: 'Kept an errand' }))
    expect(screen.queryByRole('listitem')).toBeNull()
    expect(screen.getByText('Kept your errand: merge #1 once its checks pass')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Details' })).toBeTruthy()
  })

  it('doesn’t open where its few words say it all, and has its links', () => {
    show([merged(1, 2)])
    expect(screen.queryByRole('button')).toBeNull()
    expect(screen.getByRole('link', { name: '#2' }).getAttribute('href')).toBe('https://github.com/kestrel/api/pull/2')
  })

  it('has Undo in the row of a setting an agent changed', async () => {
    const undoSettingChange = vi.fn(async () => undefined)
    show([items.setting({}, 'set1'), kept(1)], { undoSettingChange })
    await userEvent.click(screen.getByRole('button', { name: /^Changed Review rounds, kept an errand/ }))
    await userEvent.click(
      screen.getByRole('button', { name: /^Changed Review rounds \d|^Changed Review rounds$|^Changed Review rounds/, expanded: false }),
    )
    await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
    expect(undoSettingChange).toHaveBeenCalledWith({ itemId: 'set1' })
  })

  it('says a warning as a problem, in the coordinator’s chat as in a task’s', () => {
    show([said('PR #12 came back from main’s merge queue.', { severity: 'warning' })])
    expect(screen.getByText('Althar')).toBeTruthy()
    expect(screen.getByText('PR #12 came back from main’s merge queue.')).toBeTruthy()
  })
})
