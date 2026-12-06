import { cleanup, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { BotHoldButtons } from '../../../../src/renderer/features/home/BotHoldButtons'
import { fakeClient } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * What a trusted review bot found after its pull request's rounds ran out waits for the person (code-hosts § Review and
 * triage bots): Let the lead take another sends it, Leave them lets it go. Each answers at once, as pressed, and says why where
 * it didn't go through.
 */

afterEach(cleanup)

describe('findings held for want of rounds', () => {
  it('lets the lead take another, and says so at once', async () => {
    const { client } = fakeClient()
    withServices(<BotHoldButtons taskId="t" hold="link:abc" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Let the lead take another' }))
    expect(screen.getByText('Sent to the lead.')).toBeTruthy()
    await waitFor(() => expect(client.answerBotHold).toHaveBeenCalledWith({ taskId: 't', hold: 'link:abc', answer: 'again' }))
  })

  it('leaves them, and goes back to its buttons, saying why, where that fails', async () => {
    const { client } = fakeClient()
    vi.mocked(client.answerBotHold).mockRejectedValueOnce(new Error('The runtime is busy.'))
    withServices(<BotHoldButtons taskId="t" hold="link:abc" />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Leave them' }))
    await waitFor(() => expect(client.answerBotHold).toHaveBeenCalledWith({ taskId: 't', hold: 'link:abc', answer: 'leave' }))
    expect(await screen.findByRole('alert')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Leave them' })).toBeTruthy()
  })
})
