import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { HomeState, HomesHost, HomesOverview, RemoteHome } from '../../src/homes/homes'
import { HomeView } from '../../src/renderer/features/home/HomeView'
import { useHome } from '../../src/renderer/features/home/useHome'
import { Chip, standingOf } from '../../src/renderer/features/homes/HomeConnections'
import { ManageHomes } from '../../src/renderer/features/homes/ManageHomes'
import { goesElsewhere, othersOf } from '../../src/renderer/shared/computers/otherHomes'
import { homesUi, openedAgo } from '../../src/renderer/features/homes/useHomes'
import { useStart } from '../../src/renderer/features/start/useStart'
import { fakeClient, fakeHost, home as snapshot } from '../fixtures'
import { withServices } from '../render'

/*
 * Going from home to home in the same window: the home it's on leading the
 * bar, what waits in the others, going to one at once, or apart in a window of
 * its own, from the menu, Manage homes and the home's own screen.
 */

const studio: RemoteHome = {
  id: `remote_${'1'.repeat(32)}`,
  name: 'studio',
  homeId: `home_${'2'.repeat(32)}`,
  ssh: { target: 'ana@studio.local' },
}
const cloud: RemoteHome = {
  id: `remote_${'3'.repeat(32)}`,
  name: 'Althar Cloud',
  homeId: `home_${'4'.repeat(32)}`,
  ssh: { target: 'ana@cloud.example' },
}
const local: HomeState = { current: { kind: 'local' }, connection: 'local' }
const onStudio: HomeState = { current: { kind: 'ssh', home: studio }, connection: 'connected' }
const one = (id: string, working: number, yours: number) => ({ id, name: id, ink: 'clay', working, yours })

/** studio with a call and work under way, read now; the cloud last read a while ago; this computer quiet. */
const busy: HomesOverview = {
  homes: [studio, cloud],
  windows: { local: 'local', [studio.homeId]: 'connected' },
  projects: {
    local: { live: true, list: [one('althar', 0, 0)] },
    [studio.homeId]: { live: true, list: [one('ledger', 2, 1), one('tessera', 0, 1)] },
    [cloud.homeId]: { live: false, list: [one('kestrel', 3, 4)] },
  },
  opened: { [cloud.id]: Date.now() - 3 * 24 * 60 * 60_000 },
}

const fixture = (state: HomeState = local, overview: HomesOverview = busy) => {
  const listeners = new Set<(state: HomeState) => void>()
  const homes = {
    state: vi.fn(async () => state),
    list: vi.fn(async () => overview.homes),
    overview: vi.fn(async () => overview),
    inspect: vi.fn(),
    connect: vi.fn(async () => {}),
    save: vi.fn(async () => {}),
    open: vi.fn(async (_id: string, _projectId?: string) => {}),
    openApart: vi.fn(async (_id: string) => {}),
    openNew: vi.fn(async () => {}),
    rename: vi.fn(async () => {}),
    change: vi.fn(async () => {}),
    forget: vi.fn(async () => {}),
    restore: vi.fn(async () => {}),
    cancelCheck: vi.fn(async () => {}),
    reconnect: vi.fn(async () => {}),
    report: vi.fn(),
    onState: (listener: (state: HomeState) => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    onOverview: () => () => {},
    onOpen: () => () => {},
    onProject: () => () => {},
    onNewProject: () => () => {},
  } satisfies HomesHost
  return { homes, emit: (next: HomeState) => listeners.forEach((listener) => listener(next)) }
}

const Bar = ({ homes }: { homes: HomesHost }) => (
  <header>
    <span data-testid="start">
      <Chip homes={homes} place="start" />
    </span>
    <span data-testid="end">
      <Chip homes={homes} place="end" />
    </span>
  </header>
)

afterEach(() => homesUi.set({ menu: false, dialog: null, going: null, problem: null }))

describe('the home the window is on, in its bar', () => {
  it('leads the bar where there is another home to go to, and is the plug at its end where there is none', async () => {
    const at = fixture(local, { ...busy, homes: [], projects: {} })
    const { unmount } = render(<Bar homes={at.homes} />)
    expect(await within(screen.getByTestId('end')).findByRole('button', { name: 'Computers' })).not.toBeNull()
    expect(within(screen.getByTestId('start')).queryByRole('button')).toBeNull()
    unmount()
    const again = fixture()
    render(<Bar homes={again.homes} />)
    const chip = await within(screen.getByTestId('start')).findByRole('button', { name: 'This Mac. Computers' })
    expect(chip.textContent).toContain('This Mac')
    expect(within(screen.getByTestId('end')).queryByRole('button')).toBeNull()
  })

  it('says something waits in another home, by the dot and to a screen reader, and nothing where nothing does', async () => {
    const at = fixture()
    const { unmount } = render(<Bar homes={at.homes} />)
    const chip = await screen.findByRole('button', { name: 'This Mac. Computers' })
    const described = chip.getAttribute('aria-describedby')
    expect(described === null ? null : document.getElementById(described)?.textContent).toBe('Something needs you in another home')
    unmount()
    const quiet = fixture(local, { ...busy, projects: { ...busy.projects, [studio.homeId]: { live: true, list: [one('ledger', 2, 0)] } } })
    render(<Bar homes={quiet.homes} />)
    expect((await screen.findByRole('button', { name: 'This Mac. Computers' })).getAttribute('aria-describedby')).toBeNull()
  })

  it('lists every home with what waits there, what runs, or when it was last opened, this window’s first', async () => {
    const at = fixture()
    render(<Bar homes={at.homes} />)
    await userEvent.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    const menu = within(await screen.findByRole('menu', { name: 'Computers' }))
    const items = menu.getAllByRole('menuitem').slice(0, 3)
    expect(items.map((item) => item.textContent)).toEqual([
      'This MacThis window',
      'studioana@studio.local2 things need you',
      'Althar Cloudana@cloud.example3 days ago',
    ])
  })

  it('goes to a home in place: its name and a spinner on the chip at once, until the window is hidden', async () => {
    const at = fixture()
    render(<Bar homes={at.homes} />)
    await userEvent.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'studio' }))
    expect(at.homes.open).toHaveBeenCalledExactlyOnceWith(studio.id)
    expect(screen.getByRole('button', { name: 'studio. Computers' })).not.toBeNull()
    expect(screen.queryByRole('menu')).toBeNull()
    // Its window took this one's place: this one hidden, nothing is under way here any more.
    const hidden = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    act(() => void document.dispatchEvent(new Event('visibilitychange')))
    hidden.mockRestore()
    expect(await screen.findByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
  })

  it('settles going when another window comes to the front instead, or after a while where none says so', async () => {
    const at = fixture()
    render(<Bar homes={at.homes} />)
    await userEvent.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Althar Cloud' }))
    expect(screen.getByRole('button', { name: 'Althar Cloud. Computers' })).not.toBeNull()
    // Still in front, and shown: nothing yet.
    act(() => void document.dispatchEvent(new Event('visibilitychange')))
    expect(screen.getByRole('button', { name: 'Althar Cloud. Computers' })).not.toBeNull()
    act(() => void window.dispatchEvent(new Event('blur')))
    expect(await screen.findByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
    vi.useFakeTimers()
    try {
      act(() => homesUi.set({ going: 'studio' }))
      expect(screen.getByRole('button', { name: 'studio. Computers' })).not.toBeNull()
      act(() => void vi.advanceTimersByTime(20_000))
      expect(screen.getByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('opens a home apart, in a window of its own, picked with ⌘ held; in place where the window can’t', async () => {
    const at = fixture()
    const user = userEvent.setup()
    const { unmount } = render(<Bar homes={at.homes} />)
    await user.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await user.keyboard('{Meta>}')
    await user.click(await screen.findByRole('menuitem', { name: 'studio' }))
    await user.keyboard('{/Meta}')
    expect(at.homes.openApart).toHaveBeenCalledExactlyOnceWith(studio.id)
    expect(at.homes.open).not.toHaveBeenCalled()
    // Nothing goes on in this window: the chip stays as it was.
    expect(screen.getByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
    unmount()
    const older = fixture()
    const homes: HomesHost = { ...older.homes, openApart: undefined }
    render(<Bar homes={homes} />)
    await user.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await user.keyboard('{Meta>}')
    await user.click(await screen.findByRole('menuitem', { name: 'studio' }))
    await user.keyboard('{/Meta}')
    expect(older.homes.open).toHaveBeenCalledExactlyOnceWith(studio.id)
  })

  it('names the home in a home’s window, and this computer in its menu, a press away', async () => {
    const at = fixture(onStudio)
    render(<Bar homes={at.homes} />)
    await userEvent.click(await screen.findByRole('button', { name: 'studio, over SSH. Computers' }))
    const menu = within(await screen.findByRole('menu', { name: 'Computers' }))
    expect(menu.getAllByRole('menuitem').map((item) => item.textContent?.split('ana@')[0])).toContain('This Mac')
    await userEvent.click(menu.getByRole('menuitem', { name: 'This Mac' }))
    expect(at.homes.open).toHaveBeenCalledExactlyOnceWith('local')
    expect(screen.getByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
  })
})

describe('the window’s homes, as the menu and Home say them', () => {
  it('leaves out the window’s own home, and counts only what a window on a home reads now', () => {
    const others = othersOf(onStudio, busy)
    expect(others.map((home) => [home.name, home.yours, home.working, home.live])).toEqual([
      ['This Mac', 0, 0, true],
      ['Althar Cloud', 0, 0, false],
    ])
    expect(othersOf(local, null).map((home) => home.name)).toEqual([])
  })

  it('has somewhere else to go with a saved home, or from a home’s window, and nowhere from this computer alone', () => {
    expect(goesElsewhere(local, busy)).toBe(true)
    expect(goesElsewhere(local, { ...busy, homes: [] })).toBe(false)
    expect(goesElsewhere(local, null)).toBe(false)
    expect(goesElsewhere(onStudio, { ...busy, homes: [] })).toBe(true)
  })

  it('says how each stands: its calls, what runs, a dropped connection, or when it was last opened', () => {
    const [here, studioHome, cloudHome] = [
      { id: 'local', key: 'local', name: 'This Mac', local: true, yours: 0, working: 0, live: true },
      { id: studio.id, key: studio.homeId, name: 'studio', local: false, yours: 0, working: 2, live: true },
      { id: cloud.id, key: cloud.homeId, name: 'Althar Cloud', local: false, yours: 0, working: 0, live: false },
    ] as const
    expect(standingOf({ ...studioHome, yours: 3 }, busy, openedAgo)).toBe(3)
    expect(standingOf(studioHome, busy, openedAgo)).toBe('2 running')
    expect(standingOf(here, busy, openedAgo)).toBeNull()
    expect(standingOf(cloudHome, busy, openedAgo)).toBe('3 days ago')
    expect(standingOf(cloudHome, { ...busy, windows: { [cloud.homeId]: 'disconnected' } }, openedAgo)).toBe('Disconnected')
  })
})

describe('Manage homes', () => {
  it('opens a home in this window’s place, or in a window of its own from its menu or with ⌘ held', async () => {
    const at = fixture()
    const user = userEvent.setup()
    const onClose = vi.fn()
    const { rerender } = render(<ManageHomes homes={at.homes} overview={busy} here={local} onClose={onClose} onConnect={vi.fn()} />)
    await user.click(screen.getByRole('button', { name: 'studio, more' }))
    await user.click(await screen.findByRole('menuitem', { name: 'Open in a new window' }))
    await waitFor(() => expect(at.homes.openApart).toHaveBeenCalledExactlyOnceWith(studio.id))
    expect(onClose).toHaveBeenCalled()
    rerender(<ManageHomes homes={at.homes} overview={busy} here={local} onClose={onClose} onConnect={vi.fn()} />)
    await user.click(screen.getByRole('button', { name: 'Althar Cloud, more' }))
    await user.keyboard('{Control>}')
    await user.click(await screen.findByRole('menuitem', { name: 'Open' }))
    await user.keyboard('{/Control}')
    await waitFor(() => expect(at.homes.openApart).toHaveBeenLastCalledWith(cloud.id))
    rerender(<ManageHomes homes={at.homes} overview={busy} here={local} onClose={onClose} onConnect={vi.fn()} />)
    await user.click(screen.getByRole('button', { name: 'studio, more' }))
    await user.click(await screen.findByRole('menuitem', { name: 'Open' }))
    await waitFor(() => expect(at.homes.open).toHaveBeenCalledWith(studio.id, undefined))
  })

  it('opens it in place where the window can’t open one apart, and offers neither for the window’s own home', async () => {
    const at = fixture(onStudio)
    const homes: HomesHost = { ...at.homes, openApart: undefined }
    render(<ManageHomes homes={homes} overview={busy} here={onStudio} onClose={vi.fn()} onConnect={vi.fn()} />)
    await userEvent.click(screen.getByRole('button', { name: 'studio, more' }))
    expect(screen.queryByRole('menuitem', { name: 'Open in a new window' })).toBeNull()
    await userEvent.keyboard('{Escape}')
    await userEvent.click(screen.getByRole('button', { name: 'Althar Cloud, more' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Open in a new window' }))
    await waitFor(() => expect(at.homes.open).toHaveBeenCalledWith(cloud.id))
  })
})

describe('Home, over the home the window is on', () => {
  function Screen() {
    return <HomeView model={useHome()} start={useStart()} onProject={vi.fn()} onTalk={vi.fn()} onTask={vi.fn()} />
  }

  it('names the other homes where something waits, each a press from going there', async () => {
    const at = fixture()
    const { client } = fakeClient({ getHome: vi.fn(async () => snapshot()) })
    withServices(<Screen />, client, fakeHost({ homes: at.homes }))
    const line = within(await screen.findByRole('navigation', { name: 'In your other homes' }))
    expect(line.getAllByRole('button').map((button) => button.getAttribute('aria-label'))).toEqual(['studio, 2 things need you there'])
    await userEvent.click(line.getByRole('button', { name: 'studio, 2 things need you there' }))
    expect(at.homes.open).toHaveBeenCalledExactlyOnceWith(studio.id)
  })

  it('says nothing of other homes where nothing waits there, or where the window has no homes', async () => {
    const { client } = fakeClient({ getHome: vi.fn(async () => snapshot()) })
    withServices(<Screen />, client)
    await screen.findByRole('heading', { name: 'Home', level: 1 })
    expect(screen.queryByRole('navigation', { name: 'In your other homes' })).toBeNull()
  })
})
