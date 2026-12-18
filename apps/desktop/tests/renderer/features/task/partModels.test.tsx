import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { type ChecksSummary, type ThreadSnapshot, workerPreviewAddress } from '@althar/contracts'

import { kindsOf, partsOf, partsText, type PartsActions } from '../../../../src/renderer/features/task/parts'
import { change, snapshot } from '../../../fixtures'

const actions = (): PartsActions => ({
  seeChanges: vi.fn(),
  merge: vi.fn(),
  postReview: vi.fn(),
  stopLaunch: vi.fn(),
  openUrl: vi.fn(),
  openRun: vi.fn(),
  toOutputs: vi.fn(),
  askLead: vi.fn(),
})
const thread = (over: Partial<ThreadSnapshot['task']>) => {
  const base = snapshot()
  return { ...base, task: { ...base.task, ...over } }
}
const checks = (over: Partial<ChecksSummary> = {}): ChecksSummary => ({
  outcome: 'passed',
  passed: 2,
  failed: 0,
  running: 0,
  total: 2,
  failing: [],
  list: [],
  ...over,
})

describe('a task’s parts where it has little or several kinds of work', () => {
  it('folds its changed files into one bar, keeps binary files uncounted, and asks before removing uncommitted work', async () => {
    const files: ThreadSnapshot['task']['files'] = Array.from({ length: 6 }, (_, at) => ({
      path: `file-${at}.ts`,
      from: null,
      status: 'modified',
      add: 2,
      del: 1,
      binary: at === 0,
      uncommitted: at < 2,
    }))
    const workToward = vi.fn(async () => null),
      removeFolder = vi.fn(),
      open = vi.fn(),
      seeChanges = vi.fn()
    const part = partsOf(thread({ files }), {
      ...actions(),
      seeChanges,
      workToward,
      removeFolder,
      changesKey: 'Ctrl+D',
      openInEditor: { name: 'Zed', open },
    }).find((one) => one.id === 'worktree')
    render(<>{part?.body}</>)
    // The bar counts the lines of what isn't binary, and opens into every file.
    expect(screen.getByText('6 files changed')).toBeTruthy()
    expect(screen.getByText('+10')).toBeTruthy()
    expect(screen.queryByText('file-5.ts')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Show the 6 files' }))
    expect(screen.getByText('file-5.ts')).toBeTruthy()
    const remove = part?.actions?.find((one) => one.label === 'Remove')
    expect(remove?.confirm?.says).toBe('2 files aren’t committed. They’d be lost.')
    part?.actions?.find((one) => one.label === 'Zed')?.onClick?.()
    expect(open).toHaveBeenCalledOnce()
    part?.actions?.find((one) => one.label === 'See the changes')?.onClick?.()
    expect(seeChanges).toHaveBeenCalledOnce()
    // See the changes is last, in violet; with nothing pushed, working toward another moves its branch onto it.
    expect(part?.actions?.at(-1)).toMatchObject({ label: 'See the changes', variant: 'signal', kbd: 'Ctrl+D' })
    await userEvent.click(screen.getByRole('button', { name: /Work toward/ }))
    expect(screen.getByText('Its branch moves onto it.')).toBeTruthy()
    await userEvent.type(screen.getByRole('textbox', { name: 'Another branch to work toward' }), '   ')
    await userEvent.click(screen.getByRole('button', { name: 'Work toward it' }))
    expect(workToward).not.toHaveBeenCalled()
    await userEvent.type(screen.getByRole('textbox'), ' release/next ')
    await userEvent.click(screen.getByRole('button', { name: 'Work toward it' }))
    expect(workToward).toHaveBeenCalledWith('release/next')
  })

  it.each([
    {
      said: 'a followed pull request open',
      changes: [change({ state: 'open', change: { id: 'ws_1', name: null } })],
      here: [],
      note: 'Its commits go to a new pull request into it.',
    },
    {
      said: 'only a named change’s pull request open, which the header’s Work toward doesn’t move',
      changes: [change({ state: 'open', change: { id: 'ws_2', name: 'Docs' } })],
      here: [],
      note: 'Its branch moves onto it.',
    },
    {
      said: 'its branch pushed, with no pull request',
      changes: [],
      here: [
        {
          repository: 'api',
          name: 'api',
          branch: 'althar/retry',
          head: null,
          remote: { name: 'origin', branch: 'althar/retry', pushed: true, ahead: 0, newPullRequest: null },
        },
      ],
      note: 'Its branch moves onto it.',
    },
    {
      said: 'one repository with a pull request open and one without',
      changes: [change({ state: 'open', change: { id: 'ws_1', name: null } })],
      here: [{ repository: 'web', name: 'web', branch: 'althar/retry', head: null }],
      note: 'With an open pull request, its commits go to a new one into it; without, its branch moves onto it.',
    },
    {
      said: 'a pull request open that Althar can’t place',
      changes: [change({ state: 'open' })],
      here: [],
      note: 'With an open pull request, its commits go to a new one into it; without, its branch moves onto it.',
    },
  ])('says what working toward another branch does with $said', async ({ changes, here, note }) => {
    const part = partsOf(thread({ changes, here }), { ...actions(), workToward: vi.fn(async () => null) }).find(
      (one) => one.id === 'worktree',
    )
    render(<>{part?.body}</>)
    await userEvent.click(screen.getByRole('button', { name: /Work toward/ }))
    expect(screen.getByText(note)).toBeTruthy()
  })

  it.each([
    { url: null, label: undefined, name: undefined, expected: 'bun test' },
    { url: null, label: 'Tests', name: undefined, expected: 'Tests' },
    { url: 'https://localhost:5320/', label: undefined, name: undefined, expected: 'localhost:5320' },
    { url: 'https://localhost:5320/', label: undefined, name: 'Preview', expected: 'Preview' },
  ])('names a running command as $expected and stops that run alone', ({ url, label, name, expected }) => {
    const act = actions()
    const launch = {
      id: 'r1',
      runnableId: null,
      taskId: 't1',
      where: 'This task',
      command: 'bun test',
      url,
      startedAt: '2026-11-12T10:00:00Z',
      ended: null,
      ...(label === undefined ? {} : { label }),
      ...(name === undefined ? {} : { name }),
    }
    const parts = partsOf(
      thread({ worktree: null, launches: [launch, { ...launch, id: 'done', ended: { at: launch.startedAt, code: 0 } }] }),
      act,
    )
    expect(parts).toHaveLength(1)
    expect(parts[0]?.name).toBe(expected)
    parts[0]?.actions?.find((one) => one.label === 'Stop')?.onClick?.()
    expect(act.stopLaunch).toHaveBeenCalledExactlyOnceWith('r1')
    if (url !== null) {
      // Beside the conversation, as a run's address opens.
      parts[0]?.actions?.find((one) => one.label === 'Open')?.onClick?.()
      expect(act.openRun).toHaveBeenCalledWith(url)
    }
  })
  it('names a run on a worker by where it answers there, and opens it beside', () => {
    const act = actions()
    const url = workerPreviewAddress('proj_' + 'a'.repeat(32), 'proc_' + 'b'.repeat(32))
    const launch = {
      id: 'r1',
      runnableId: null,
      taskId: 't1',
      where: 'This task',
      command: 'bun dev',
      url,
      shown: 'hermes-box:5173',
      workerId: 'wrk_' + '3'.repeat(32),
      startedAt: '2026-11-12T10:00:00Z',
      ended: null,
    }
    const [part] = partsOf(thread({ worktree: null, launches: [launch] }), act)
    expect(part?.name).toBe('hermes-box:5173')
    part?.actions?.find((one) => one.label === 'Open')?.onClick?.()
    expect(act.openRun).toHaveBeenCalledWith(url)
  })
  it.each([
    { state: 'merged', draft: false, checks: null, word: 'Merged' },
    { state: 'closed', draft: false, checks: null, word: 'Closed' },
    { state: 'open', draft: true, checks: null, word: 'Draft' },
    { state: 'open', draft: false, checks: checks({ outcome: 'none', total: 0, passed: 0 }), word: 'Open' },
    { state: 'open', draft: false, checks: checks({ outcome: 'running', running: 1 }), word: 'Open · checks running' },
    { state: 'open', draft: false, checks: checks({ outcome: 'failed', failed: 2 }), word: 'Open · 2 checks fail' },
    { state: 'open', draft: false, checks: checks(), word: 'Open · checks pass' },
  ] as const)('says a $state pull request with its own checks: $word', ({ state, draft, checks, word }) => {
    const act = actions()
    const pr = change({ state, draft, checks })
    const part = partsOf(thread({ worktree: null, changes: [pr] }), act).find((one) => one.id.startsWith('pr:'))
    expect(part?.detail).toBe(word)
    part?.actions?.find((one) => one.label === 'On GitHub')?.onClick?.()
    expect(act.openUrl).toHaveBeenCalledWith(pr.url)
    if (checks?.outcome === 'running') expect(part?.facts).toContainEqual(['Checks', '1 running'])
    if (checks?.outcome === 'none') expect(part?.facts).toContainEqual(['Checks', 'None'])
  })

  describe('where only a check its host doesn’t require failed (#1117)', () => {
    const site = checks({
      outcome: 'failed',
      passed: 2,
      failed: 1,
      total: 3,
      failing: ['Workers Builds: althar-site'],
      list: [
        { name: 'check', state: 'passed', summary: null },
        { name: 'test', state: 'passed', summary: null },
        { name: 'Workers Builds: althar-site', state: 'failed', summary: 'Build failed' },
      ],
    })
    const needs = (required: ReadonlyArray<string>) => [{ kind: 'checks', state: 'met', have: 2, need: 2, required }] as const
    const rowOf = (pr: ReturnType<typeof change>, act = actions()) =>
      partsOf(thread({ worktree: null, changes: [pr] }), act).find((one) => one.id.startsWith('pr:'))

    it('reads as passing, offers Merge, and says the optional failure quietly, with no Fix it', () => {
      const act = actions()
      const part = rowOf(change({ draft: false, checks: site, needs: needs(['check', 'test']) }), act)
      expect(part?.detail).toBe('Open · checks pass')
      expect(part?.tone).toBe('you')
      expect(part?.facts).toContainEqual(['Checks', '2 pass, 1 optional failed'])
      expect(part?.actions?.map((one) => one.label)).not.toContain(partsText.fixIt)
      expect(part?.actions?.some((one) => one.label.startsWith('Merge'))).toBe(true)
      expect(part?.body).toBeUndefined()
    })

    it('still fails on a required check, asking the lead to fix only that one', () => {
      const act = actions()
      const both = checks({
        ...site,
        failed: 2,
        failing: ['test', 'Workers Builds: althar-site'],
        list: [
          { name: 'check', state: 'passed', summary: null },
          { name: 'test', state: 'failed', summary: null },
          { name: 'Workers Builds: althar-site', state: 'failed', summary: null },
        ],
      })
      const part = rowOf(change({ draft: false, checks: both, needs: needs(['check', 'test']) }), act)
      expect(part?.detail).toBe('Open · 1 check fails')
      expect(part?.tone).toBe('bad')
      part?.actions?.find((one) => one.label === partsText.fixIt)?.onClick?.()
      expect(act.askLead).toHaveBeenCalledWith(partsText.fixAsk(['test'], 'PR'))
    })

    it('counts every check where its host names none', () => {
      expect(rowOf(change({ draft: false, checks: site }))?.detail).toBe('Open · 1 check fails')
    })
  })

  it('offers Merge when checks pass in Merge’s place while its checks run, waits with Don’t merge, and says why it came back', () => {
    const running = change({ draft: false, checks: checks({ outcome: 'running', passed: 1, running: 1 }) })
    const green = { waiting: vi.fn(() => false), back: vi.fn((): string | null => null), onPress: vi.fn(), onLeave: vi.fn() }
    const rowOf = () =>
      partsOf(thread({ worktree: null, changes: [running] }), { ...actions(), whenGreen: green }).find((one) => one.id.startsWith('pr:'))
    const offered = rowOf()
    expect(offered?.tone).toBe('you')
    expect(offered?.act).toMatchObject({ label: 'Merge when checks pass', standing: null, whenGreen: true })
    offered?.act?.onClick?.()
    expect(green.onPress).toHaveBeenCalledWith(running.url, running.head)
    // Stacked on another open pull request: Merge merges that one first, so nothing held to this head alone is offered.
    const stacked = { ...running, change: { id: 'w2', name: 'Retry', below: 'PR #7' } }
    expect(
      partsOf(thread({ worktree: null, changes: [stacked] }), { ...actions(), whenGreen: green }).find((one) => one.id.startsWith('pr:'))
        ?.act,
    ).toBeUndefined()
    // Without it, nothing to press while checks run, as before.
    expect(partsOf(thread({ worktree: null, changes: [running] }), actions()).find((one) => one.id.startsWith('pr:'))?.act).toBeUndefined()
    green.waiting.mockReturnValue(true)
    const waiting = rowOf()
    expect(waiting?.act).toMatchObject({ standing: 'waiting', whenGreen: true })
    waiting?.act?.onLeave?.()
    expect(green.onLeave).toHaveBeenCalledWith(running.url)
    expect(waiting?.actions?.map((one) => one.label)).toContain('Don’t merge')
    // In its host's queue now: still Don't merge, from its row.
    const queued = partsOf(thread({ worktree: null, changes: [{ ...running, queued: true }] }), { ...actions(), whenGreen: green }).find(
      (one) => one.id.startsWith('pr:'),
    )
    expect(queued?.act).toMatchObject({ standing: 'queued', whenGreen: true })
    expect(queued?.act?.onLeave).toBeTypeOf('function')
    green.waiting.mockReturnValue(false)
    green.back.mockReturnValue('Not merged: a new commit was pushed.')
    expect(rowOf()?.facts).toContainEqual([partsText.notMerged, 'Not merged: a new commit was pushed.'])
  })

  it('offers a Local checkout’s move back, and lets a waiting move be called off', () => {
    const move = vi.fn(),
      dropMove = vi.fn(),
      act = { ...actions(), move, dropMove }
    const local = partsOf(thread({ local: true, files: [], branch: null }), act).find((one) => one.id === 'worktree')
    expect(local?.name).toBe('Local')
    local?.actions?.find((one) => one.label === 'Move to a worktree')?.onClick?.()
    expect(move).toHaveBeenCalledWith('worktree')
    const waiting = partsOf(thread({ moving: { to: 'checkout', why: 'Another task has the checkout.' } }), act).find(
      (one) => one.id === 'worktree',
    )
    expect(waiting?.detail).toBe('Another task has the checkout.')
    waiting?.actions?.find((one) => one.label === 'Call it off')?.onClick?.()
    expect(dropMove).toHaveBeenCalledOnce()
    // A move between the workspace and a worker that waits for its lead's turn says why, and is called off there too.
    const dropPlace = vi.fn()
    const placing = partsOf(thread({ placing: { to: 'workspace', why: 'Moves to This Mac once its lead’s turn ends.' } }), {
      ...act,
      dropPlace,
    }).find((one) => one.id === 'worktree')
    expect(placing?.detail).toBe('Moves to This Mac once its lead’s turn ends.')
    placing?.actions?.find((one) => one.label === 'Call it off')?.onClick?.()
    expect(dropPlace).toHaveBeenCalledOnce()
    // Going there at once, before the runtime's word: no reason yet, nothing to call off.
    const going = partsOf(thread({ placing: { to: 'workspace', why: '' } }), { ...act, dropPlace }).find((one) => one.id === 'worktree')
    expect(going?.actions?.map((one) => one.label)).toEqual(['Move to Local'])
    // On a worker, its work is in its folder there: it comes to the home before it can work Local, so Local isn't offered.
    const away = partsOf(thread({ workerId: `wrk_${'a'.repeat(32)}` }), act).find((one) => one.id === 'worktree')
    expect(away?.actions?.map((one) => one.label)).not.toContain('Move to Local')
    expect(partsText.uncommitted(1)).toBe('1 file isn’t committed. They’d be lost.')
    expect(partsText.uncommitted(2)).toBe('2 files aren’t committed. They’d be lost.')
  })

  it('keeps a change’s row with its pull request and its own Ship, rather than showing it twice', () => {
    const shipChange = vi.fn()
    const pr = change({ draft: false, checks: checks(), change: { id: 'w1', name: 'Retry', waitsFor: 'the schema' } })
    const line = {
      id: 'w1',
      name: 'Retry',
      branch: 'althar/retry',
      stackedOn: 'Schema',
      waitsFor: 'the schema',
      url: pr.url,
      waiting: true,
      helper: null,
    }
    const parts = partsOf(thread({ worktree: null, changes: [pr], lines: [line] }), { ...actions(), shipChange })
    expect(parts).toHaveLength(1)
    expect(parts[0]).toMatchObject({ name: 'Retry', detail: 'PR · Waits for the schema to merge · Commits waiting for Ship' })
    parts[0]?.actions?.find((one) => one.label === 'Ship')?.onClick?.()
    expect(shipChange).toHaveBeenCalledWith('Retry')
    const noPr = partsOf(thread({ worktree: null, changes: [], lines: [{ ...line, url: null }] }), actions())
    expect(noPr[0]?.detail).toBe('Waits for the schema to merge · Commits waiting for Ship')
    expect(noPr[0]?.actions).toEqual([])
  })

  it('lists a helper on the task’s own change without a Stop where none is available', () => {
    const part = partsOf(thread({ worktree: null, helpers: [{ id: 'h1', name: 'Check it', change: null, model: 'Haiku' }] }), actions())[0]
    expect(part).toMatchObject({ detail: 'On the task’s change, Haiku', actions: [] })
  })

  it('offers no new parts after settling and offers a worktree to a chat that has none', () => {
    expect(kindsOf(thread({ phase: 'settled' }), actions()).every((one) => one.form === undefined)).toBe(true)
    const act = actions(),
      done = vi.fn()
    const worktree = kindsOf(thread({ worktree: null }), act).find((one) => one.kind === 'worktree')
    render(<>{worktree?.form?.(done)}</>)
    screen.getByRole('button', { name: 'Ask the lead' }).click()
    expect(act.askLead).toHaveBeenCalledWith('Make this a change: a worktree and a branch of its own, reviewed, ending in a pull request.')
    expect(done).toHaveBeenCalledOnce()
  })

  it('opens a new pull request from the task’s branch when attaching is unavailable', async () => {
    const openChange = vi.fn(),
      done = vi.fn()
    const kind = kindsOf(thread({ branch: null }), { ...actions(), openChange }).find((one) => one.kind === 'pr')
    render(<>{kind?.form?.(done)}</>)
    expect(screen.getByText(/From its branch, as a draft/)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Open it' }))
    expect(openChange).toHaveBeenCalledOnce()
    expect(done).toHaveBeenCalledOnce()
  })

  it('attaches an existing pull request from either the only form or the open-or-attach switch', async () => {
    const attach = vi.fn(),
      openChange = vi.fn(),
      done = vi.fn()
    const base = thread({ branch: 'althar/retry' })
    const justAttach = kindsOf(base, { ...actions(), attach }).find((one) => one.kind === 'pr')
    const view = render(<>{justAttach?.form?.(done)}</>)
    await userEvent.type(screen.getByRole('textbox', { name: 'Its link, or its number' }), ' #12 ')
    await userEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(attach).toHaveBeenLastCalledWith('#12')
    view.unmount()
    const both = kindsOf(base, { ...actions(), attach, openChange }).find((one) => one.kind === 'pr')
    render(<>{both?.form?.(done)}</>)
    await userEvent.click(screen.getByRole('radio', { name: 'One that exists' }))
    await userEvent.type(screen.getByRole('textbox', { name: 'Its link, or its number' }), '#13')
    await userEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(attach).toHaveBeenLastCalledWith('#13')
    expect(openChange).not.toHaveBeenCalled()
    expect(done).toHaveBeenCalledTimes(2)
  })
})

describe('a task’s issues as parts', () => {
  const issue = (product: 'linear' | 'github', key: string, ref = key) => ({
    product,
    ref,
    key,
    title: `Work for ${key}`,
    url: `https://example.com/${key}`,
    status: { name: 'Todo', category: 'todo' as const },
    priority: null,
    container: null,
  })

  it('is a part for each issue it came from, on any tracker, the first with the id one issue always had', () => {
    const parts = partsOf(
      thread({
        issue: issue('linear', 'DEV-211'),
        fromIssues: [issue('linear', 'DEV-211'), { ...issue('github', '#37', 'kestrel/api#37'), partOf: true }],
      }),
      actions(),
    )
    expect(parts.filter((part) => part.id.startsWith('issue')).map((part) => [part.id, part.name])).toEqual([
      ['issue', 'DEV-211'],
      ['issue:github:kestrel/api#37', '#37'],
    ])
  })

  it('is its one issue from a runtime that sends no list', () => {
    const parts = partsOf(thread({ issue: issue('linear', 'DEV-211') }), actions())
    expect(parts.filter((part) => part.id.startsWith('issue')).map((part) => part.name)).toEqual(['DEV-211'])
  })
})
