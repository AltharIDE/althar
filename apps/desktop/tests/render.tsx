import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { expect } from 'vitest'

import type { Board, View } from '@althar/client-store'

import type { Client } from '../src/renderer/data/client'
import { follow } from '../src/renderer/data/feed'
import { makeQueryClient } from '../src/renderer/data/reads'
import { type Host, type Services, ServicesProvider } from '../src/renderer/data/Services'
import { caughtUp, startSyncNow } from '../src/renderer/data/synced'
import type { ProjectSettingsActions } from '../src/renderer/features/project/ProjectView'
import { useProjectSettings } from '../src/renderer/features/projectSettings/useProjectSettings'
import { fakeHost } from './fixtures'

/** What a window holds: the client, the host, a cache of its own, its store, holding the projects as a window does, and a watch on the client. */
export const servicesFor = (client: Client, host: Host = fakeHost()): Services => {
  const cache = makeQueryClient()
  const synced = startSyncNow(client.workspace)
  void synced.hold({ of: 'projects' })
  return { client, host, cache, feed: follow(client, cache, synced), synced }
}

/**
 * Waits for the window's store, not the clock: until it has heard every change the test emitted so far (`cursor`, where
 * the fake workspace's order stands) and read again what they touched of a project's open cards or a thread's items.
 */
export const storeSettled = (services: Services, cursor: number, of: { readonly projectId: string } | { readonly threadId: string }) => {
  const { synced } = services
  const view = 'threadId' in of ? synced.screens.thread(of.threadId) : openOf(synced.screens.board(of.projectId))
  return act(() => caughtUp(synced, view, { cursor }))
}

/** How much of a board's open cards the store holds, as what waits for it reads a collection's. */
const openOf = (board: View<Board>) => ({ subscribe: board.subscribe, getSnapshot: () => ({ held: board.getSnapshot().openHeld }) })

/** What a hook rendered alone is wrapped in, to reach for its services. */
export const providing =
  (services: Services) =>
  ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>

/** Renders a screen with the services a view model reaches for. */
export const withServices = (node: ReactNode, client: Client, host: Host = fakeHost()) =>
  render(<ServicesProvider value={servicesFor(client, host)}>{node}</ServicesProvider>)

/** A project's settings as its screen takes them, leading nowhere out of it: for a test of something else on the screen. */
export const useSettingsOf = (projectId: string): ProjectSettingsActions => ({
  model: useProjectSettings(projectId, () => undefined),
  onConnections: () => undefined,
})

/** Picks one of the Layout checks in a project's header's ⋯: a pane, to show or hide it, or which side the conversation is on. */
export const pickLayout = async (name: 'Conversation' | 'Board' | 'Conversation on the right') => {
  await userEvent.click(await screen.findByRole('button', { name: 'More' }))
  await userEvent.click(await screen.findByRole('menuitemcheckbox', { name }))
}

/** All a control's description says: its row's line and what is under its ⓘ. */
export const descriptionOf = (control: HTMLElement) =>
  (control.getAttribute('aria-describedby') ?? '')
    .split(' ')
    .map((id) => document.getElementById(id)?.textContent ?? '')
    .join(' ')

/** What a row's ⓘ says, by the row's name, or a section's, by its ⓘ's own (`About …`): opened by focus, as from the keyboard. */
export const infoOf = async (scope: ReturnType<typeof within>, name: string) => {
  const info = scope.getByRole('button', { name: name.startsWith('About ') ? name : `More about ${name.toLowerCase()}` })
  await act(async () => info.focus())
  const words = (await screen.findByRole('tooltip')).textContent
  await act(async () => info.blur())
  await waitFor(() => expect(screen.queryByRole('tooltip')).toBeNull())
  return words
}
