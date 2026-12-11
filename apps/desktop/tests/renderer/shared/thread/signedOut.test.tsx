import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { Room } from '@althar/ui/foundations'

import { useBoard } from '../../../../src/renderer/features/board/useBoard'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { ProjectView } from '../../../../src/renderer/features/project/ProjectView'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import type { SettingsWays } from '../../../../src/renderer/features/settings/setting/open'
import { coordinatorSnapshot, fakeClient, items } from '../../../fixtures'
import { useSettingsOf, withServices } from '../../../render'

/*
 * A coordinator whose agent is signed out says so plainly in its thread,
 * and its error leads to signing in: Sign in again opens Settings at that
 * agent's sign-in, and Try again, once it is signed in, gives the turn what
 * the person said in it again.
 */

const ways = (): SettingsWays => ({ signIn: vi.fn(), agents: vi.fn(), connections: vi.fn() })

function Project({ settingsWays }: { settingsWays: SettingsWays }) {
  return (
    <ProjectView
      model={useProject('p1')}
      board={useBoard('p1')}
      connections={useConnections()}
      settings={useSettingsOf('p1')}
      onTask={vi.fn()}
      room={Room.Talk}
      ways={settingsWays}
    />
  )
}

const signedOut = items.notice({
  severity: 'error',
  title: 'Claude Code is signed out.',
  description: 'The key for the work account was revoked.',
  failure: 'auth_required',
})

describe('a signed-out coordinator, in its thread', () => {
  it('leads to signing its agent in again, then trying the turn again', async () => {
    const settingsWays = ways()
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () =>
        coordinatorSnapshot({ retryable: true, items: [items.you('What is left on the checkout?'), signedOut] }),
      ),
    })
    withServices(<Project settingsWays={settingsWays} />, client)
    expect(await screen.findByText('Claude Code is signed out.')).toBeTruthy()
    // Not the agent's raw words as the headline: they stand under it, where they say more.
    expect(screen.getByText('The key for the work account was revoked.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign in again' }))
    expect(settingsWays.signIn).toHaveBeenCalledWith('claude-code')
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(client.tryAgain).toHaveBeenCalledWith({ threadId: 'thc' })
  })
})

describe('a failed turn of an agent since turned off', () => {
  const withModels = async (off: boolean) => {
    const offered = await fakeClient().client.getModels()
    const { client } = fakeClient({
      getModels: vi.fn(async () => offered.map((one) => (one.agentId === 'claude-code' ? { ...one, off } : one))),
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ retryable: true, items: [items.you('Anything left?'), signedOut] })),
    })
    withServices(<Project settingsWays={ways()} />, client)
    await screen.findByText('Claude Code is signed out.')
  }

  it('offers no sign-in to it', async () => {
    await withModels(true)
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Sign in again' })).toBeNull())
  })

  it('still offers it while the agent is on', async () => {
    await withModels(false)
    expect(screen.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
  })
})
