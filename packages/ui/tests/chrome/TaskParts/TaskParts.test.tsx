import { render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { PartLines, PartShots, type PartKind, TaskParts, type TaskPartModel } from '../../../src/chrome/TaskParts/TaskParts'

/*
 * A task's parts: their marks in the bar, the first four with what waits first, opening a popover that drills into a
 * part in place, acts from a row where something waits, asks before an action that loses something, and adds one by
 * the form for its kind.
 */

const part = (id: string, more: Partial<TaskPartModel> = {}): TaskPartModel => ({ id, icon: 'pr', name: `#${id}`, detail: 'Open', ...more })

const openParts = async (name: RegExp = /^Parts, /) => {
  await userEvent.click(screen.getByRole('button', { name }))
  return within(await screen.findByRole('dialog'))
}

describe('a task’s parts in the bar', () => {
  it('shows four marks, what waits first, and how many more, and says when something waits', () => {
    render(<TaskParts parts={[part('1'), part('2'), part('3'), part('4'), part('5', { tone: 'you' }), part('6')]} />)
    const stack = screen.getByRole('button', { name: 'Parts, 6, something waits on you' })
    expect(stack.textContent).toBe('+2')
    expect(stack.firstElementChild?.getAttribute('data-tone')).toBe('you')
  })

  it('with no parts, offers Add behind a plus, and with nothing to add, nothing at all', async () => {
    const form = vi.fn(() => <p>The form</p>)
    const { unmount } = render(<TaskParts parts={[]} kinds={[{ kind: 'pr', icon: 'pr', name: 'A pull request', about: 'Opened', form }]} />)
    const parts = await openParts(/This task’s parts/)
    expect(parts.getByRole('button', { name: 'Add' })).toBeTruthy()
    unmount()

    const { container } = render(<TaskParts parts={[]} kinds={[{ kind: 'pr', icon: 'pr', name: 'A pull request', about: 'Opened' }]} />)
    expect(container.innerHTML).toBe('')
  })
})

describe('the parts, open', () => {
  it('acts from the row of what waits, and opens the part where its act does nothing of its own', async () => {
    const merge = vi.fn()
    render(
      <TaskParts
        parts={[
          part('635', { tone: 'you', act: { label: 'Merge', onClick: merge } }),
          part('639', {
            tone: 'bad',
            detail: '1 check fails',
            act: { label: 'See the check' },
            facts: [['Checks', '11 pass, 1 fails']],
            actions: [{ label: 'Ask the lead to fix it', onClick: vi.fn() }],
          }),
        ]}
      />,
    )
    const parts = await openParts()
    await userEvent.click(parts.getByRole('button', { name: 'Merge' }))
    expect(merge).toHaveBeenCalledOnce()

    await userEvent.click(parts.getByRole('button', { name: 'See the check' }))
    expect(parts.getByText('11 pass, 1 fails')).toBeTruthy()
    expect(parts.getByRole('button', { name: 'Ask the lead to fix it' })).toBeTruthy()
    await userEvent.click(parts.getByRole('button', { name: 'Back' }))
    expect(parts.getByRole('button', { name: 'See the check' })).toBeTruthy()
  })

  it('opens a waiting merge’s part from its row where its Merge has nothing of its own to do', async () => {
    render(<TaskParts parts={[part('635', { tone: 'you', facts: [['Title', 'Runs stay']], act: { label: 'Merge', standing: null } })]} />)
    const parts = await openParts()
    await userEvent.click(parts.getByRole('button', { name: 'Merge' }))
    expect(parts.getByText('Runs stay')).toBeTruthy()
  })

  it('asks first before an action that loses something, and does it only once told to', async () => {
    const remove = vi.fn()
    render(
      <TaskParts
        parts={[
          part('worktree', {
            name: 'Worktree',
            actions: [
              {
                label: 'Remove',
                variant: 'danger',
                onClick: remove,
                confirm: { says: 'Its changes go with it.', keep: 'Keep it', go: 'Remove it' },
              },
            ],
          }),
        ]}
      />,
    )
    const parts = await openParts()
    await userEvent.click(parts.getByRole('button', { name: /Worktree/ }))
    await userEvent.click(parts.getByRole('button', { name: 'Remove' }))
    expect(parts.getByText('Its changes go with it.')).toBeTruthy()
    await userEvent.click(parts.getByRole('button', { name: 'Keep it' }))
    expect(remove).not.toHaveBeenCalled()

    await userEvent.click(parts.getByRole('button', { name: 'Remove' }))
    await userEvent.click(parts.getByRole('button', { name: 'Remove it' }))
    expect(remove).toHaveBeenCalledOnce()
    expect(parts.queryByText('Its changes go with it.')).toBeNull()
  })

  it('offers merging past the queue where an open part’s Merge may', async () => {
    const bypass = vi.fn()
    render(
      <TaskParts
        parts={[part('635', { actions: [{ label: 'Merge', onClick: vi.fn(), standing: null, onBypassQueue: bypass, variant: 'danger' }] })]}
      />,
    )
    const parts = await openParts()
    await userEvent.click(parts.getByRole('button', { name: '#635' }))
    expect(parts.getByRole('button', { name: 'Merge' })).toBeTruthy()
    expect(parts.getByRole('button', { name: 'Other ways to merge' })).toBeTruthy()
  })

  it('adds one by the form for its kind, offering only kinds with one, and goes back a step at a time', async () => {
    const kinds: ReadonlyArray<PartKind> = [
      {
        kind: 'review',
        icon: 'answer',
        name: 'A review',
        about: 'By another model',
        form: (done) => (
          <button type="button" onClick={done}>
            Ask for it
          </button>
        ),
      },
      { kind: 'issue', icon: 'list', name: 'An issue', about: 'Not here now' },
    ]
    render(<TaskParts parts={[part('635')]} kinds={kinds} />)
    const parts = await openParts()
    await userEvent.click(parts.getByRole('button', { name: 'Add' }))
    expect(parts.queryByText('An issue')).toBeNull()
    await userEvent.click(parts.getByRole('button', { name: /A review/ }))
    expect(parts.getByRole('button', { name: 'Ask for it' })).toBeTruthy()
    // Back from the form is the kinds; back from the kinds, the parts.
    await userEvent.click(parts.getByRole('button', { name: 'Back' }))
    expect(parts.getByRole('button', { name: /A review/ })).toBeTruthy()
    await userEvent.click(parts.getByRole('button', { name: /A review/ }))
    await userEvent.click(parts.getByRole('button', { name: 'Ask for it' }))
    expect(parts.getByRole('button', { name: '#635' })).toBeTruthy()
  })
})

describe('what a part shows', () => {
  it('shows at most eight pictures, and lines as paths or as they come', () => {
    const shots = Array.from({ length: 10 }, (_, at) => ({ id: `s${at}`, src: `/shot-${at}.png`, label: `Shot ${at + 1}` }))
    render(
      <>
        <PartShots shots={shots} />
        <PartLines
          lines={[
            ['src/pay.ts', '+4 −1'],
            ['✗ e2e · macOS', '', 'text'],
            ['logo.png', ''],
          ]}
        />
      </>,
    )
    expect(screen.getAllByRole('img')).toHaveLength(8)
    expect(screen.getByAltText('Shot 8')).toBeTruthy()
    expect(screen.getAllByRole('listitem').map((row) => row.textContent)).toEqual(['src/pay.ts+4 −1', '✗ e2e · macOS', 'logo.png'])
  })
})
