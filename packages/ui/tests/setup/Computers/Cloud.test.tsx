import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { CloudLine, CloudPage, type CloudUse } from '../../../src/setup/Computers/Cloud'

/*
 * Althar Cloud's use this month as Computers' line and its own page say it: the spend against the limit, where the
 * month ends at this pace or the day it reaches the limit, and its two controls.
 */

const use = (more: Partial<CloudUse> = {}): CloudUse => ({
  spent: 12,
  limit: 40,
  hours: 10,
  tasks: 4,
  daily: [2, 4, 6],
  running: [],
  auto: true,
  rate: '$0.42 an hour a task',
  month: { days: 30, today: 10, name: 'November', first: '1 Nov', last: '30 Nov', next: '1 December' },
  ...more,
})

const lineOf = (given: CloudUse) => {
  const { container, unmount } = render(<CloudLine use={given} onClick={vi.fn()} />)
  const words = container.textContent
  unmount()
  return words
}

describe('Althar Cloud’s line in Computers', () => {
  it('says how it takes tasks and where the month ends at this pace', () => {
    expect(lineOf(use())).toBe('Althar CloudRuns tasks that would waitThis month$12 of $40On pace for $36')
    expect(lineOf(use({ spent: 12.5, limit: null, auto: false }))).toBe(
      'Althar CloudRuns the tasks you send thereThis month$12.50On pace for $38',
    )
  })

  it('says the day it reaches its limit at this pace, and once it has, that tasks wait', () => {
    expect(lineOf(use({ spent: 20 }))).toContain('At this pace, the limit by 20 November')
    expect(lineOf(use({ spent: 40 }))).toContain('At the limit: tasks wait for a worker')
    expect(lineOf(use({ spent: 0 }))).toContain('On pace for $0')
  })

  it('opens Althar Cloud’s page', async () => {
    const onClick = vi.fn()
    render(<CloudLine use={use()} onClick={onClick} />)
    await userEvent.click(screen.getByRole('button', { name: /Althar Cloud/ }))
    expect(onClick).toHaveBeenCalledOnce()
  })
})

describe('Althar Cloud’s page', () => {
  const page = (given: CloudUse) => {
    const calls = { onAuto: vi.fn(), onLimit: vi.fn(), onLeave: vi.fn() }
    render(<CloudPage use={given} {...calls} />)
    return calls
  }

  it('shows what runs there now, each with its agent where it has one', () => {
    page(
      use({
        running: [
          { id: 't1', title: 'Find the flaky test', project: 'Halyard', time: '14 min' },
          { id: 't2', title: 'Write the docs', project: 'Kestrel', time: '6 min' },
        ],
      }),
    )
    expect(screen.getByText('Find the flaky test')).toBeTruthy()
    expect(screen.getByText('Kestrel · 6 min')).toBeTruthy()
    expect(screen.queryByText('Nothing running')).toBeNull()
  })

  it('takes tasks that would wait as its switch says, and leaves', async () => {
    const calls = page(use())
    expect(screen.getByText('A task that would wait for a computer starts here instead.')).toBeTruthy()
    await userEvent.click(screen.getByRole('switch', { name: /Run tasks here when they would wait/ }))
    expect(calls.onAuto).toHaveBeenCalledWith(false)
    await userEvent.click(screen.getByRole('button', { name: 'Stop using Althar Cloud' }))
    expect(calls.onLeave).toHaveBeenCalledOnce()
  })

  it('shows the limit it has, and no limit where it has none', () => {
    page(use({ limit: 100 }))
    expect(screen.getByRole('combobox', { name: 'Monthly limit' }).textContent).toBe('$100')
    page(use({ limit: null }))
    expect(screen.getAllByRole('combobox', { name: 'Monthly limit' })[1]?.textContent).toBe('No limit')
  })

  it('sets the limit in dollars, or none', async () => {
    const calls = page(use())
    await userEvent.click(screen.getByRole('combobox', { name: 'Monthly limit' }))
    await userEvent.click(await screen.findByRole('option', { name: '$100' }))
    expect(calls.onLimit).toHaveBeenLastCalledWith(100)
    await userEvent.click(screen.getByRole('combobox', { name: 'Monthly limit' }))
    await userEvent.click(await screen.findByRole('option', { name: 'No limit' }))
    expect(calls.onLimit).toHaveBeenLastCalledWith(null)
  })
})
