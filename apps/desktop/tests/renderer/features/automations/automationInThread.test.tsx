import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { HeardAutomationCard } from '@althar/contracts'

import { AutomationInThread } from '../../../../src/renderer/features/automations/AutomationInThread'
import type { AutomationActions } from '../../../../src/renderer/features/automations/useAutomations'
import { agents, definition, fakeClient } from '../../../fixtures'
import { withServices } from '../../../render'

/* An automation's card in the coordinator's thread, as the runtime gives it, and what a press on it sends. */

const shown = (card: Partial<HeardAutomationCard>) => {
  const turnOn = vi.fn(() => Promise.resolve())
  const onOpen = vi.fn()
  withServices(
    <AutomationInThread
      card={{
        automationId: 'auto1',
        definition: definition(),
        was: null,
        ask: null,
        state: 'proposed',
        nextAt: null,
        revision: 3,
        ...card,
      }}
      itemId="it1"
      project="kestrel"
      agents={agents.slice(0, 2)}
      actions={{ turnOn } as unknown as AutomationActions}
      onOpen={onOpen}
    />,
    fakeClient().client,
  )
  return { turnOn, onOpen }
}
const struck = () => [...document.querySelectorAll('s')].map((was) => was.textContent)

describe('an automation’s card in the coordinator’s thread', () => {
  it('marks each thing a change moved against what the person approved, not what the coordinator made of it before', async () => {
    const lead = { agentId: 'claude-code', model: null }
    const { turnOn } = shown({
      definition: definition({
        name: 'Merge train',
        prompt: 'Merge whatever passes.',
        lead: { ...lead, effort: 'high' },
        work: { kind: 'review', newPushes: true },
        minutes: 120,
      }),
      was: definition({ name: 'Merge train', prompt: 'Merge whatever passes.', lead: { ...lead, effort: 'high' }, minutes: 120 }),
      approved: definition({ lead: { ...lead, effort: 'low' } }),
    })
    await waitFor(() => expect(struck()).toHaveLength(5))
    expect(struck()).toEqual([
      'was Morning review',
      'was Review the pull requests opened since yesterday by anyone but me.',
      expect.stringMatching(/, low effort$/),
      'was Off',
      'was 45 minutes',
    ])
    expect(screen.getByText(/, high effort$/)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Update' }))
    expect(turnOn).toHaveBeenCalledWith('auto1', 'it1', 3)
  })

  it('asks nothing once what it asked about changed: it says so, and opens it as it is now', async () => {
    const { onOpen } = shown({ ask: { what: 'resume', done: false }, state: 'paused', changed: true })
    expect(screen.getByText('It changed since this was asked. Look at it again first.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Resume' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Open in Automations' }))
    expect(onOpen).toHaveBeenCalledWith('auto1')
  })
})
