import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { MAP_HALYARD, MAP_HOSTS, MAP_KESTREL } from '../../../src/fixtures/setup/setup'
import { device } from '../../../src/foundations/device'
import { ChangeTarget, HostReach } from '../../../src/foundations/vocabulary'
import { RepositoryMap, type RepositoryMapProps } from '../../../src/setup/RepositoryMap/RepositoryMap'

/*
 * A project's repositories as modules on the left, fanning into the hosts their work goes to on the right, a wire
 * from each to its host, drawn from where the cards are: every card is one height.
 */

const map = (more: Partial<RepositoryMapProps> = {}) => {
  const props: RepositoryMapProps = { repositories: MAP_KESTREL, hosts: MAP_HOSTS, ...more }
  const shown = render(<RepositoryMap {...props} />)
  return { ...shown, again: (next: Partial<RepositoryMapProps>) => shown.rerender(<RepositoryMap {...props} {...next} />) }
}

const wires = () => [...document.querySelectorAll('svg g')]
/** Where each wire starts and ends, down the map. */
const ends = () =>
  wires().map((g) => {
    const [, from, to] = /^M \S+ (\S+) C .* (\S+)$/u.exec(g.querySelector('path')?.getAttribute('d') ?? '') ?? []
    return [Number(from), Number(to)]
  })
const hostTop = (name: string) => Number.parseFloat(screen.getByRole('region', { name }).style.top)

describe('where each repository’s work goes', () => {
  it('groups the folders by their host, so no wires cross, those staying here last with none', () => {
    map({
      repositories: [
        { id: 'notes', name: 'kestrel-notes', where: '~/code/kestrel-notes' },
        MAP_KESTREL[2]!,
        MAP_KESTREL[0]!,
        MAP_KESTREL[1]!,
      ],
    })
    const here = within(screen.getByRole('list', { name: `On ${device.this}` }))
    expect(here.getAllByRole('listitem').map((card) => card.textContent?.split('~')[0])).toEqual([
      'kestrel-app',
      'kestrel-api',
      'kestrel-infra',
      'kestrel-notes',
    ])
    expect(wires()).toHaveLength(3)
    expect(screen.getByText(`Its work stays on ${device.this}.`)).toBeInTheDocument()
  })

  it('sets each host at the middle of its folders, its wires ending there', () => {
    map()
    // kestrel-app and kestrel-api on GitHub, at 27 and 89: GitHub's card is centred on 58.
    expect(hostTop('GitHub') + 32).toBe(58)
    expect(ends().map(([, to]) => to)).toEqual([58, 58, hostTop('GitLab') + 32])
  })

  it('keeps each host clear of the one above, however their folders fall', () => {
    map({
      repositories: [
        { id: 'a', name: 'a', where: '~/a', remote: { host: 'github', path: 'k/a' } },
        { id: 'b', name: 'b', where: '~/b', remote: { host: 'gitlab', path: 'k/b' } },
      ],
    })
    expect(hostTop('GitHub')).toBe(0)
    expect(hostTop('GitLab')).toBe(64 + 8)
  })

  it('says a host is connected without naming whose account where it doesn’t know, and dashes the wires to one it isn’t', () => {
    map({ hosts: [{ ...MAP_HOSTS[0]!, account: undefined }, MAP_HOSTS[1]!] })
    expect(within(screen.getByRole('region', { name: 'GitHub' })).getByText('Connected')).toBeInTheDocument()
    expect(wires().map((g) => g.getAttribute('class')?.includes('dashed') ?? false)).toEqual([false, false, true])
  })

  it('says a fork’s pushes and pull requests as the person set them, for a screen reader', () => {
    const fork = (target: ChangeTarget, canPush?: boolean) =>
      MAP_HALYARD.map((one) => ({ ...one, fork: { upstream: 'halyard/api', target, ...(canPush === undefined ? {} : { canPush }) } }))
    const { again } = map({ repositories: fork(ChangeTarget.Upstream) })
    expect(screen.getByText('It pushes to balazs/halyard-api on GitHub, and its pull requests open on halyard/api.')).toBeInTheDocument()
    again({ repositories: fork(ChangeTarget.Fork) })
    expect(screen.getByText(/and its pull requests open on balazs\/halyard-api\.$/u)).toBeInTheDocument()
    again({ repositories: fork(ChangeTarget.UpstreamBranch, true) })
    expect(screen.getByText('It pushes to halyard/api on GitHub, and its pull requests open on halyard/api.')).toBeInTheDocument()
    // The host has said since that the person can't: its branches stay on the fork.
    again({ repositories: fork(ChangeTarget.UpstreamBranch, false) })
    expect(screen.getByText(/^It pushes to balazs\/halyard-api/u)).toBeInTheDocument()
  })

  it('names a host it has no details of by how the remote names it', () => {
    map({ repositories: [{ ...MAP_KESTREL[0]!, remote: { host: 'git.kestrel.dev', path: 'kestrel/app' } }] })
    expect(screen.getByText('Its work goes to kestrel/app on git.kestrel.dev.')).toBeInTheDocument()
  })
})

describe('its cards', () => {
  it('open a repository’s page, and say where one isn’t on this device', () => {
    const onOpen = vi.fn()
    map({ repositories: [MAP_KESTREL[0]!, { id: 'away', name: 'kestrel-away' }], hosts: MAP_HOSTS.slice(0, 1), onOpen })
    fireEvent.click(screen.getByRole('button', { name: /^kestrel-app/ }))
    expect(onOpen).toHaveBeenCalledWith('app')
    expect(screen.getByRole('button', { name: /^kestrel-away/ })).toHaveTextContent(`Not on ${device.this}`)
  })

  it('light the wire of the one pointed at or focused, to its host', () => {
    map({ onOpen: () => {} })
    const card = screen.getByRole('button', { name: /^kestrel-api/ })
    fireEvent.pointerEnter(card)
    expect(wires().map((g) => g.hasAttribute('data-lit'))).toEqual([false, true, false])
    fireEvent.pointerLeave(card)
    fireEvent.focus(card)
    expect(wires()[1]?.hasAttribute('data-lit')).toBe(true)
    fireEvent.blur(card)
    expect(wires().some((g) => g.hasAttribute('data-lit'))).toBe(false)
  })

  it('give the focus back to the one the person came back from', () => {
    map({ onOpen: () => {}, focused: 'infra' })
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^kestrel-infra/ }))
  })

  it('are only said, with nothing to press, where the page can’t open them', () => {
    map()
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('wait at the foot while a folder is read', () => {
    map({ repositories: MAP_KESTREL.slice(0, 1), reading: [{ id: 'docs', name: 'kestrel-docs', where: '~/code/kestrel-docs' }] })
    const reading = screen.getAllByRole('listitem').at(-1)!
    expect(reading.getAttribute('aria-busy')).toBe('true')
    expect(within(reading).getByText('Reading…')).toBeInTheDocument()
  })

  it('arrive once they are on the map, those already there staying still, their wires fading in with them', () => {
    const { again } = map({ repositories: MAP_KESTREL.slice(0, 2) })
    expect(document.querySelectorAll('.arrives, .fresh')).toHaveLength(0)
    again({ repositories: MAP_KESTREL })
    expect(screen.getAllByRole('listitem').filter((card) => card.classList.contains('arrives'))).toHaveLength(1)
    expect(wires().map((g) => g.classList.contains('fresh'))).toEqual([false, false, true])
  })
})

describe('a host', () => {
  it('offers to connect it, or in violet to sign in again, named for the host', () => {
    const onConnect = vi.fn()
    map({ hosts: [{ ...MAP_HOSTS[0]!, reach: HostReach.SignInAgain }, MAP_HOSTS[1]!], onConnect })
    expect(screen.getByRole('region', { name: 'GitHub' })).toHaveTextContent('Its sign-in stopped working')
    fireEvent.click(screen.getByRole('button', { name: 'Sign in to GitHub again' }))
    fireEvent.click(screen.getByRole('button', { name: 'Connect GitLab' }))
    expect(onConnect.mock.calls).toEqual([['github'], ['gitlab']])
  })

  it('it doesn’t connect to says so, with nothing to press', () => {
    map({
      repositories: [{ ...MAP_KESTREL[0]!, remote: { host: 'git.northwind.io', path: 'ops/infra' } }],
      hosts: [{ id: 'git.northwind.io', name: 'git.northwind.io', reach: HostReach.Unknown }],
      onConnect: () => {},
    })
    const host = within(screen.getByRole('region', { name: 'git.northwind.io' }))
    expect(host.getByText('Not a host Althar connects to')).toBeInTheDocument()
    expect(host.queryByRole('button')).toBeNull()
  })

  it('isn’t drawn where nothing goes to it, nor the wires, where nothing goes anywhere', () => {
    map({ repositories: [{ id: 'notes', name: 'kestrel-notes', where: '~/code/kestrel-notes' }] })
    expect(screen.queryByRole('region')).toBeNull()
    expect(wires()).toHaveLength(0)
  })
})
