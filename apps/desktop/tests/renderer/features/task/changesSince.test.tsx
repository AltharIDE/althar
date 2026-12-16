import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { DiffFrom, DiffRanges, ThreadSnapshot } from '@althar/contracts'

import { roundWords, missingWords } from '../../../../src/renderer/features/task/outputs/diffRange'
import { TaskView } from '../../../../src/renderer/features/task/TaskView'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { change, changed, fakeClient, snapshot } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A task's diff since the person looked, or since a round (decisions: desktop-app § A diff since you looked): Review
 * the diff opens on what changed since they looked where a round since answered a review; the whole change is a press
 * away; and a round's files are read as it is picked, the choice showing at once.
 */

function Task() {
  return <TaskView model={useTask('th1')} onBack={vi.fn()} />
}

const file = (path: string, more: Partial<ThreadSnapshot['task']['files'][number]> = {}) => ({
  path,
  from: null,
  status: 'modified' as const,
  add: 2,
  del: 1,
  binary: false,
  uncommitted: false,
  ...more,
})

const RANGES: DiffRanges = {
  seen: { at: '2026-12-14T13:02:00.000Z', turn: 'turn_seen', files: [file('src/limit.ts', { add: 9, del: 3 })], earlier: 1 },
  rounds: [{ turn: 'turn_review', at: '2026-12-14T14:40:00.000Z', ask: { kind: 'review', findings: 3 } }],
  answered: true,
  missing: null,
}

const diffOf = async ({ path }: { path: string }) => ({
  file: file(path),
  lines: [
    { kind: 'hunk' as const, text: '@@ -1 +1 @@' },
    { kind: 'removed' as const, old: 1, text: 'const tries = 3' },
    { kind: 'added' as const, new: 1, text: 'const tries = 5' },
  ],
  truncated: false,
  whole: true,
})

const thread = (session: Partial<NonNullable<ThreadSnapshot['session']>> = {}) => {
  const base = snapshot()
  return snapshot({
    task: {
      ...base.task,
      branch: 'althar/retry',
      baseRef: 'origin/main',
      changes: [change()],
      files: [file('README.md'), file('src/limit.ts')],
    },
    session: base.session === null ? null : { ...base.session, ...session },
  })
}

const opened = (more: Parameters<typeof fakeClient>[0] = {}) => {
  const getFileDiff = vi.fn(diffOf)
  const seeTaskDiff = vi.fn(async () => null)
  const { client, emit } = fakeClient({
    getFileDiff,
    seeTaskDiff,
    getDiffRanges: vi.fn(async () => RANGES),
    getChangedFiles: vi.fn(async () => ({ files: RANGES.seen?.files ?? [], earlier: RANGES.seen?.earlier ?? 0 })),
    getThread: vi.fn(async () => thread()),
    ...more,
  })
  withServices(<Task />, client)
  return { getFileDiff, seeTaskDiff, client, emit }
}

describe('a task’s diff since a point', () => {
  it('opens on what changed since the person looked after a review was answered, the whole change a press away', async () => {
    const { getFileDiff, seeTaskDiff } = opened()
    await userEvent.keyboard('o')
    await userEvent.click(await screen.findByRole('button', { name: /Review the diff/ }))
    const view = await screen.findByRole('dialog', { name: 'Changes' })

    // Only the file changed since, its diff read from the look, and the line saying how much and from when.
    expect(await within(view).findByText('12 lines in 1 file')).toBeTruthy()
    expect(within(view).getByRole('button', { name: 'since you looked' })).toBeTruthy()
    await waitFor(() =>
      expect(getFileDiff).toHaveBeenCalledWith({ taskId: 't1', path: 'src/limit.ts', from: { kind: 'after', turn: 'turn_seen' } }),
    )
    expect(within(view).queryByRole('button', { name: /README\.md/ })).toBeNull()
    // The look is kept once the points were read.
    await waitFor(() => expect(seeTaskDiff).toHaveBeenCalledWith({ taskId: 't1' }))

    // The rest of the change: one press, at once.
    await userEvent.click(within(view).getByRole('button', { name: '1 more changed earlier' }))
    expect(within(view).getByText('2 files')).toBeTruthy()
    expect(within(view).getByRole('button', { name: /README\.md/ })).toBeTruthy()
  })

  it('keeps the look as the diff opens, and opens on what changed since where a round answered while the task stayed open', async () => {
    // Read as the task opened: nothing since the look. Read as the diff opens, once its look is kept: a round since
    // answered comments, from the look its keeping answered, not whatever is kept by then.
    const before = { at: '2026-12-14T13:02:00.000Z', turn: 'turn_seen' }
    const order: string[] = []
    const getDiffRanges = vi.fn(async ({ looked }: { taskId: string; looked?: { at: string; turn: string | null } | null }) => {
      order.push(looked === undefined ? 'points' : 'points from the look before')
      return looked?.turn === before.turn ? RANGES : { ...RANGES, seen: null, answered: false }
    })
    const seeTaskDiff = vi.fn(async () => {
      order.push('look')
      return before
    })
    opened({ getDiffRanges, seeTaskDiff })
    await userEvent.keyboard('o')
    await waitFor(() => expect(order).toContain('points'))
    await userEvent.click(await screen.findByRole('button', { name: /Review the diff/ }))
    const view = await screen.findByRole('dialog', { name: 'Changes' })

    expect(await within(view).findByRole('button', { name: 'since you looked' })).toBeTruthy()
    expect(within(view).getByText('12 lines in 1 file')).toBeTruthy()
    // The look first, at once, then the points it opens with.
    expect(seeTaskDiff).toHaveBeenCalledOnce()
    expect(order.indexOf('look')).toBeLessThan(order.indexOf('points from the look before'))
  })

  it('reads the file it is on again where its opening moves the look it is measured from, the same file picked', async () => {
    // As the task had them: since a look at turn A. Another window looked at turn B since, which this opening's keeping
    // answers: the same file changed since both, its lines otherwise.
    const at = (turn: string) => ({ ...RANGES, seen: { ...(RANGES.seen as NonNullable<DiffRanges['seen']>), turn } })
    const getDiffRanges = vi.fn(async ({ looked }: { taskId: string; looked?: { at: string; turn: string | null } | null }) =>
      at(looked?.turn ?? 'turn_a'),
    )
    let look: (value: { at: string; turn: string }) => void = () => {}
    const seeTaskDiff = vi.fn(() => new Promise<{ at: string; turn: string }>((resolve) => (look = resolve)))
    const getFileDiff = vi.fn(async ({ path, from }: { path: string; from?: DiffFrom }) => ({
      ...(await diffOf({ path })),
      lines: [
        { kind: 'hunk' as const, text: '@@ -1 +1 @@' },
        { kind: 'added' as const, new: 1, text: `since ${from === undefined || from.kind === 'base' ? 'the base' : from.turn}` },
      ],
    }))
    opened({ getDiffRanges, seeTaskDiff, getFileDiff })
    await userEvent.keyboard('o')
    await waitFor(() => expect(getDiffRanges).toHaveBeenCalled())
    await userEvent.click(await screen.findByRole('button', { name: /Review the diff/ }))
    const view = await screen.findByRole('dialog', { name: 'Changes' })
    // Opened on since you looked as the task had it, from turn A, while its look is kept.
    expect(await within(view).findByText('since turn_a')).toBeTruthy()

    look({ at: '2026-12-14T15:00:00.000Z', turn: 'turn_b' })
    // From turn B now, on the same file: its lines from B, never A's under B's line.
    expect(await within(view).findByText('since turn_b')).toBeTruthy()
    expect(within(view).queryByText('since turn_a')).toBeNull()
    expect(getFileDiff).toHaveBeenLastCalledWith({ taskId: 't1', path: 'src/limit.ts', from: { kind: 'after', turn: 'turn_b' } })
  })

  it('reads its points and the file it is on again as a turn ends, though no file’s size changed', async () => {
    const { getFileDiff, client, emit } = opened()
    await userEvent.keyboard('o')
    await userEvent.click(await screen.findByRole('button', { name: /Review the diff/ }))
    const view = await screen.findByRole('dialog', { name: 'Changes' })
    expect(await within(view).findByText('12 lines in 1 file')).toBeTruthy()
    await waitFor(() => expect(getFileDiff).toHaveBeenCalled())
    const points = vi.mocked(client.getDiffRanges).mock.calls.length
    const reads = getFileDiff.mock.calls.length

    // A turn ends that changed a line of a file already changed, `return 2` to `return 3`: its size stays.
    vi.mocked(client.getThread).mockImplementation(async () => thread({ turnEndedAt: '2026-12-14T15:10:00.000Z' }))
    act(() => emit(changed('provider_session', 's1')))
    await waitFor(() => expect(vi.mocked(client.getDiffRanges).mock.calls.length).toBeGreaterThan(points))
    await waitFor(() => expect(getFileDiff.mock.calls.length).toBeGreaterThan(reads))
    expect(getFileDiff).toHaveBeenLastCalledWith({ taskId: 't1', path: 'src/limit.ts', from: { kind: 'after', turn: 'turn_seen' } })
  })

  it('shows a round as it is picked, reads its files behind it, and goes back with a line where they can’t be read', async () => {
    let answer: (value: { files: ReturnType<typeof file>[]; earlier: number }) => void = () => {}
    const getChangedFiles = vi.fn(
      () =>
        new Promise<{ files: ReturnType<typeof file>[]; earlier: number }>((resolve) => {
          answer = resolve
        }),
    )
    opened({ getChangedFiles, getDiffRanges: vi.fn(async () => ({ ...RANGES, answered: false })) })
    await userEvent.keyboard('o')
    await userEvent.click(await screen.findByRole('button', { name: /Review the diff/ }))
    const view = await screen.findByRole('dialog', { name: 'Changes' })
    // Nothing answered since the look: the whole change.
    expect(await within(view).findByRole('button', { name: 'since the base' })).toBeTruthy()

    await userEvent.click(within(view).getByRole('button', { name: 'since the base' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Review: 3 findings' }))
    // At once: the choice, and its files being read.
    expect(within(view).getByRole('button', { name: 'since the review’s 3 findings' })).toBeTruthy()
    expect(within(view).getByText('Reading what changed')).toBeTruthy()
    expect(getChangedFiles).toHaveBeenCalledWith({ taskId: 't1', from: { kind: 'before', turn: 'turn_review' } })
    answer({ files: [file('README.md', { add: 1, del: 0 })], earlier: 1 })
    expect(await within(view).findByText('1 line in 1 file')).toBeTruthy()

    // A round whose files can't be read goes back to what was shown, and says why.
    getChangedFiles.mockImplementationOnce(() => Promise.reject(new Error('The task’s worktree is gone.')))
    await userEvent.click(within(view).getByRole('button', { name: 'since the review’s 3 findings' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Since the base' }))
    await userEvent.click(within(view).getByRole('button', { name: 'since the base' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: 'Review: 3 findings' }))
    expect(await within(view).findByRole('status')).toBeTruthy()
    expect(within(view).getByRole('button', { name: 'since the base' })).toBeTruthy()
  })
})

describe('the words of a point', () => {
  const at = new Date('2026-12-14T16:00:00')
  it('names a round by what it was asked, and says why a point isn’t offered', () => {
    const round = (ask: DiffRanges['rounds'][number]['ask']) => roundWords({ turn: 't', at: '2026-12-14T09:05:00', ask }, at)
    expect(round({ kind: 'person', text: 'also handle the empty cart', comments: 0 })).toMatchObject({
      label: 'You: also handle the empty cart',
      since: 'since “also handle the empty cart”',
    })
    expect(round({ kind: 'person', text: '', comments: 2 })).toMatchObject({
      label: 'You: 2 comments on lines',
      since: 'since your 2 comments',
    })
    expect(round({ kind: 'review', findings: 1 })).toMatchObject({ label: 'Review: 1 finding' })
    expect(round({ kind: 'review', findings: 0 })).toMatchObject({ label: 'Review', since: 'since the review' })
    expect(round({ kind: 'news', text: 'Checks failed on #12' })).toMatchObject({ label: 'Checks failed on #12' })
    expect(round({ kind: 'other' })).toMatchObject({ label: 'A round', since: 'since a round' })
    expect(missingWords('local')).toContain('a folder of your own')
    expect(missingWords('unkept')).toContain('didn’t keep')
    expect(missingWords('moved')).toContain('moved')
    expect(missingWords('other')).toBe('Some points aren’t offered here.')
    expect(missingWords(null)).toBeNull()
  })
})
