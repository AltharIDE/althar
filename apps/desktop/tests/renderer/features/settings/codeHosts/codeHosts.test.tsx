import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type ConnectionSummary } from '@althar/contracts'

import type { Section } from '../../../../../src/renderer/features/settings/setting/sections'
import { SettingsPage } from '../../../../../src/renderer/features/settings/SettingsPage'
import { useStart } from '../../../../../src/renderer/features/start/useStart'
import { connectionList, fakeClient, githubConnection } from '../../../../fixtures'
import { withServices } from '../../../../render'

/*
 * Settings › Code hosts and trackers: each connection a module, saying who Althar is there or that it is signed out,
 * its Sign in again at its end and Disconnect on hover; another server or workspace added from the section's head;
 * each walk in opened in place of the page, and back as it ends. Connecting itself, step by step, is the walk's
 * (tests/renderer/features/connections/outside.test.tsx).
 */

function Settings() {
  const [section, setSection] = useState<Section>('code-hosts')
  return <SettingsPage start={useStart({ recheck: true })} section={section} onSection={setSection} />
}

const linear = (id: string, name: string): ConnectionSummary => ({
  ...githubConnection,
  id,
  product: 'linear',
  name: 'Linear',
  webUrl: 'https://linear.app',
  account: { login: 'mate.kokai', name: 'Mate' },
  workspace: { key: name.toLowerCase(), name },
})

const listing = (connections: ReadonlyArray<ConnectionSummary>, products = connectionList.products) =>
  vi.fn(async () => ({ ...connectionList, products: [...products], connections: [...connections] }))

const region = async (name: string) => within(await screen.findByRole('region', { name }))

describe('code hosts and trackers', () => {
  it('says who Althar is on each, and a server’s connection by its address, signed out in violet with Sign in again', async () => {
    const stopped = { ...githubConnection, id: 'conn3', webUrl: 'https://git.kestrel.dev', state: 'reauth_required' as const }
    const { client } = fakeClient({ listConnections: listing([githubConnection, stopped]) })
    withServices(<Settings />, client)
    const hosts = await region('Code hosts')
    expect(await hosts.findByText('Connected as you')).toBeTruthy()
    expect(hosts.getByText('GitHub · git.kestrel.dev')).toBeTruthy()
    // Signed out, said as needing the person, and the nav's dot says it too.
    expect(hosts.getByText(/Signed out as you/).textContent).toContain('needs you')
    expect(screen.getByRole('button', { name: 'Code hosts and trackers, needs you' })).toBeTruthy()
    // Sign in again opens that connection's walk in place of the page, under its name, and comes back.
    await userEvent.click(hosts.getByRole('button', { name: 'Sign in again to git.kestrel.dev' }))
    expect(await screen.findByRole('heading', { name: 'GitHub · git.kestrel.dev' })).toBeTruthy()
    expect(await screen.findByText('Its token stopped working.')).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'Code hosts' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Back to code hosts and trackers' }))
    expect(await screen.findByRole('region', { name: 'Code hosts' })).toBeTruthy()
  })

  it('disconnects one at once, and puts it back, saying why, where it stays', async () => {
    let refuse: (why: Error) => void = () => {}
    const { client } = fakeClient({
      listConnections: listing([githubConnection]),
      disconnect: vi.fn(() => new Promise<void>((_, reject) => (refuse = reject))),
    })
    withServices(<Settings />, client)
    const hosts = await region('Code hosts')
    expect(await hosts.findByText('Connected as you')).toBeTruthy()
    await userEvent.click(hosts.getByRole('button', { name: 'Disconnect GitHub' }))
    expect(client.disconnect).toHaveBeenCalledWith({ connectionId: 'conn1' })
    // Gone from the list at the press, before the workspace answers.
    expect(hosts.queryByText('Connected as you')).toBeNull()
    refuse(new ApiError({ reason: 'X', message: 'GitHub didn’t answer.' }))
    expect(await screen.findByText('GitHub didn’t answer.')).toBeTruthy()
    expect(await hosts.findByText('Connected as you')).toBeTruthy()
  })

  it('adds a server beside a connected host from the section’s head, and a workspace beside Linear’s', async () => {
    const { client } = fakeClient({ listConnections: listing([githubConnection, linear('conn5', 'althar'), linear('conn6', 'FNT')]) })
    withServices(<Settings />, client)
    const trackers = await region('Trackers')
    expect(await trackers.findByText('Linear · FNT')).toBeTruthy()
    expect(trackers.getByText('Linear · althar')).toBeTruthy()
    expect(trackers.getAllByText('Connected as mate.kokai')).toHaveLength(2)
    // Each disconnects on its own, its Disconnect named for it.
    await userEvent.click(trackers.getByRole('button', { name: 'Disconnect FNT' }))
    await waitFor(() => expect(client.disconnect).toHaveBeenCalledWith({ connectionId: 'conn6' }))
    // Another workspace is the first one's walk in again, not a server's.
    expect(trackers.queryByRole('button', { name: 'Add a server…' })).toBeNull()
    await userEvent.click(trackers.getByRole('button', { name: 'Add a workspace…' }))
    expect(await screen.findByRole('heading', { name: 'Linear', level: 2 })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Back to code hosts and trackers' }))
    // A host that runs on companies' own servers takes another, by its address.
    await userEvent.click((await region('Code hosts')).getByRole('button', { name: 'Add a server…' }))
    expect(await screen.findByLabelText('Server address')).toBeTruthy()
  })

  it('asks which host takes a server where more than one could', async () => {
    const [github] = connectionList.products
    if (github === undefined) throw new Error('no GitHub')
    const gitlab = { ...github, product: 'gitlab' as const, service: 'gitlab' as const, name: 'GitLab', hostedUrl: 'https://gitlab.com' }
    const { client } = fakeClient({
      listConnections: listing(
        [githubConnection, { ...githubConnection, id: 'conn7', product: 'gitlab', name: 'GitLab', webUrl: 'https://gitlab.com' }],
        [...connectionList.products, gitlab],
      ),
    })
    withServices(<Settings />, client)
    const hosts = await region('Code hosts')
    await userEvent.click(await hosts.findByRole('button', { name: 'Add a server…' }))
    const menu = within(await screen.findByRole('menu', { name: 'Add a server' }))
    expect(menu.getByRole('menuitem', { name: 'A GitHub server' })).toBeTruthy()
    await userEvent.click(menu.getByRole('menuitem', { name: 'A GitLab server' }))
    expect(await screen.findByRole('heading', { name: 'GitLab', level: 2 })).toBeTruthy()
  })

  it('offers every service the workspace can connect that isn’t connected, after those that are, and connects one in place', async () => {
    const [github, linearProduct] = connectionList.products
    if (github === undefined || linearProduct === undefined) throw new Error('no products')
    const products = [
      github,
      { ...github, product: 'gitlab' as const, service: 'gitlab' as const, name: 'GitLab', hostedUrl: 'https://gitlab.com' },
      {
        ...github,
        product: 'bitbucket_cloud' as const,
        service: 'bitbucket' as const,
        name: 'Bitbucket',
        hostedUrl: 'https://bitbucket.org',
      },
      linearProduct,
      { ...linearProduct, product: 'clickup' as const, service: 'clickup' as const, name: 'ClickUp', hostedUrl: 'https://app.clickup.com' },
    ]
    const { client } = fakeClient({
      listConnections: vi.fn(async () => ({
        ...connectionList,
        products,
        connections: [githubConnection],
        places: [
          ...connectionList.places,
          {
            product: 'bitbucket_cloud' as const,
            webUrl: 'https://bitbucket.org',
            project: 'meridian',
            remote: null,
            repositories: ['northwind/meridian'],
          },
        ],
      })),
    })
    withServices(<Settings />, client)
    const hosts = await region('Code hosts')
    // What is connected, on its own; then the rest, first where a project's code already is.
    expect(within(await hosts.findByRole('list', { name: 'Code hosts' })).getByText('Connected as you')).toBeTruthy()
    const offered = within(hosts.getByRole('list', { name: 'Code hosts to connect' }))
    expect(offered.getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      expect.stringContaining('Bitbucketmeridian’s code is here'),
      expect.stringContaining('GitLab'),
    ])
    // Nothing connected among the trackers: every one is offered, as the section's one list.
    const trackers = await region('Trackers')
    expect(
      within(trackers.getByRole('list', { name: 'Trackers' }))
        .getAllByRole('button')
        .map((button) => button.getAttribute('aria-label')),
    ).toEqual(['Connect Linear', 'Connect ClickUp'])
    await userEvent.click(offered.getByRole('button', { name: 'Connect GitLab' }))
    expect(await screen.findByRole('heading', { name: 'GitLab', level: 2 })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Back to code hosts and trackers' }))
    expect(await screen.findByRole('list', { name: 'Code hosts to connect' })).toBeTruthy()
  })

  it('says when the list can’t be read, with the way to read it again', async () => {
    const { client } = fakeClient({
      listConnections: vi.fn(async () => Promise.reject(new ApiError({ reason: 'X', message: 'No list.' }))),
    })
    withServices(<Settings />, client)
    expect(await screen.findByText('No list.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'Code hosts' })).toBeNull()
  })
})
