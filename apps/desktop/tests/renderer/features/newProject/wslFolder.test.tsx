import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { API_VERSION, SOCKET_CALLS, type FolderReading } from '@althar/contracts'

import { makeQueryClient } from '../../../../src/renderer/data/reads'
import { draftActions, draftsOf } from '../../../../src/renderer/features/newProject/draft'
import { NewProjectView } from '../../../../src/renderer/features/newProject/NewProjectView'
import { useNewProject } from '../../../../src/renderer/features/newProject/useNewProject'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import type {
  CheckedWorkspace,
  WorkspaceSetup,
  WorkspaceState,
  WorkspacesHost,
  WorkspacesOverview,
  WslFolder,
} from '../../../../src/workspaces/workspaces'
import { fakeClient, fakeHost, remoteConnection } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A folder chosen on a PC that is in a WSL distro (\\wsl.localhost\Ubuntu\…): New project offers it as a project in
 * the distro, where its code runs beside it. Where the distro is a workspace, its window opens on New project with the
 * folder; where it isn't, Althar sets it up in the offer's place, then opens it so. Or another folder, or this one kept
 * on this PC after all. In the distro's window, the folder is taken by its path, granted by the workspace.
 */

/* The kit reads its system from the preload when it loads: a PC here. */
vi.hoisted(() => {
  ;(window as { althar?: { platform?: string } }).althar = { platform: 'win32' }
})

vi.mock('@althar/ui/foundations', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@althar/ui/foundations')>()
  const { keysFor } = await import('../../../mockKeys')
  return { ...actual, ...keysFor('win32') }
})

vi.mock('../../../../src/renderer/shared/words/device', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../../src/renderer/shared/words/device')>()
  return { ...actual, platform: 'win32', device: actual.deviceWords('win32') }
})

const workspaceId = `home_${'2'.repeat(32)}`
const checked: CheckedWorkspace = {
  checkId: 'opaque-confirmation',
  workspaceId,
  hostDeviceId: `dev_${'3'.repeat(32)}`,
  version: '0.14.2',
  apiVersion: API_VERSION,
  target: 'Ubuntu',
}
/** As the path was typed in Explorer: Windows doesn't mind a distro's case, and WSL names it Ubuntu. */
const API: WslFolder = { id: 'wslfolder_api', distro: 'ubuntu', name: 'api', where: '~/code/api' }
const reading: FolderReading = {
  kind: 'repository',
  name: 'api',
  repositories: [
    { path: '//wsl.localhost/ubuntu/home/maya/code/api', folder: null, name: 'api', branch: 'main', remote: null, commits: true },
  ],
  project: null,
}
const local: WorkspaceState = { current: { kind: 'local' }, connection: 'local' }
const saved = { id: `remote_${'5'.repeat(32)}`, name: 'Ubuntu', workspaceId, wsl: { distro: 'Ubuntu', user: 'althar' } }

/** This PC's workspaces, with WSL's Ubuntu: a workspace already, or not yet. */
const workspacesOf = (already: boolean) => {
  const listeners = new Set<(setup: WorkspaceSetup | null) => void>()
  const overview: WorkspacesOverview = { workspaces: already ? [saved] : [], windows: { local: 'local' }, projects: {}, opened: {} }
  const workspaces = {
    state: vi.fn(async () => local),
    list: vi.fn(async () => overview.workspaces),
    overview: vi.fn(async () => overview),
    wsl: vi.fn(async () => ({ installed: true, distros: [{ name: 'Ubuntu', version: 2 as const, running: true, default: true }] })),
    inspect: vi.fn(async () => checked),
    connect: vi.fn(async () => {}),
    save: vi.fn(async () => {}),
    open: vi.fn(async () => {}),
    openNew: vi.fn(async () => {}),
    rename: vi.fn(async () => {}),
    change: vi.fn(async () => {}),
    forget: vi.fn(async () => {}),
    restore: vi.fn(async () => {}),
    cancelCheck: vi.fn(async () => {}),
    reconnect: vi.fn(async () => {}),
    report: vi.fn(),
    onState: () => () => {},
    onOverview: () => () => {},
    onOpen: () => () => {},
    onProject: () => () => {},
    onNewProject: () => () => {},
    setup: vi.fn(async () => null),
    setUp: vi.fn(async () => {}),
    setupAct: vi.fn(async () => {}),
    onSetup: (listener: (setup: WorkspaceSetup | null) => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
  } satisfies WorkspacesHost
  return {
    workspaces,
    tell: (next: WorkspaceSetup | null) =>
      act(() => {
        for (const listener of listeners) listener(next)
      }),
  }
}

function NewProject() {
  return <NewProjectView model={useNewProject()} connections={useConnections()} onCreated={vi.fn()} onOpen={vi.fn()} onClose={vi.fn()} />
}

/** The tab, opened on a draft, where choosing a folder picks Ubuntu's api through Windows. */
const opened = (already: boolean) => {
  const at = workspacesOf(already)
  const fake = fakeClient({ readFolder: vi.fn(async () => reading) })
  const host = fakeHost({
    platform: 'win32',
    pickFolders: vi.fn(async (): Promise<ReadonlyArray<string>> => ['grant_api']),
    wslFolder: vi.fn(async (grant: string) => (grant === 'grant_api' ? API : null)),
    workspaces: at.workspaces,
  })
  draftsOf(fake.client).start()
  withServices(<NewProject />, fake.client, host)
  return { ...at, ...fake, host }
}

const way = (name: RegExp) => within(screen.getByRole('radiogroup', { name: 'Where its code comes from' })).getByRole('radio', { name })
const chooseApi = async () => {
  await userEvent.click(way(/^A folder/))
  await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
  return screen.findByText('Make it a project in Ubuntu')
}

describe('a folder in a WSL distro, chosen for a new project on a PC', () => {
  it('opens in the distro’s window, on New project with the folder, where the distro is a workspace already', async () => {
    const at = opened(true)
    await chooseApi()
    expect(screen.getByText('In Ubuntu, under WSL')).toBeTruthy()
    expect(screen.getByText('It opens in Ubuntu’s window, at ~/code/api, where its tasks, git and terminals run in Linux.')).toBeTruthy()
    // Not read here: its project is the distro's.
    expect(at.client.readFolder).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Open in Ubuntu' }))
    expect(at.workspaces.openNew).toHaveBeenCalledExactlyOnceWith(saved.id, API.id)
    await waitFor(() => expect(screen.queryByText('Make it a project in Ubuntu')).toBeNull())
    expect(at.workspaces.setUp).not.toHaveBeenCalled()
  })

  it('sets the distro up in the offer’s place, then opens its window on New project with the folder', async () => {
    const at = opened(false)
    await chooseApi()
    expect(screen.getByText(/Althar sets Ubuntu up as a workspace/)).toBeTruthy()
    const setUp = await screen.findByRole('button', { name: 'Set up Ubuntu and open it' })
    await waitFor(() => expect((setUp as HTMLButtonElement).disabled).toBe(false))
    await userEvent.click(setUp)
    expect(at.workspaces.setUp).toHaveBeenCalledExactlyOnceWith({ distro: 'Ubuntu' })
    // At once: its steps, in the offer's place.
    expect(screen.getByRole('list', { name: 'Setting up Ubuntu' })).toBeTruthy()
    at.tell({
      target: { distro: 'Ubuntu', user: 'althar' },
      phase: 'done',
      at: 5,
      upload: false,
      madeUser: true,
      version: '0.14.2',
      log: [],
      identity: { workspaceId, hostDeviceId: checked.hostDeviceId },
    })
    await waitFor(() => expect(at.workspaces.connect).toHaveBeenCalledExactlyOnceWith('opaque-confirmation', 'Ubuntu', API.id))
    expect(at.workspaces.inspect).toHaveBeenCalledExactlyOnceWith({ distro: 'Ubuntu', user: 'althar' })
  })

  it('keeps it on this PC after all, read across Windows’ share, or takes another folder in its place', async () => {
    const at = opened(true)
    await chooseApi()
    await userEvent.click(screen.getByRole('button', { name: 'Choose another folder' }))
    expect(at.host.pickFolders).toHaveBeenCalledTimes(2)
    expect(await screen.findByText('Make it a project in Ubuntu')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Keep it on this PC' }))
    await waitFor(() => expect(at.client.readFolder).toHaveBeenCalledExactlyOnceWith({ grant: 'grant_api' }))
    await waitFor(() => expect(screen.queryByText('Make it a project in Ubuntu')).toBeNull())
    // Read as any folder here is: its card, named after it.
    expect(await screen.findByTitle('api')).toBeTruthy()
    expect(at.workspaces.openNew).not.toHaveBeenCalled()
  })
})

describe('a folder sent to a distro’s window', () => {
  it('is granted by the workspace by its path, and read as one chosen there', async () => {
    const { client } = fakeClient({
      connection: remoteConnection(SOCKET_CALLS),
      grantWorkspaceFolder: vi.fn(async () => ({ grant: 'grant_there', where: '~/code/api' })),
      readFolder: vi.fn(async () => ({ ...reading, repositories: [{ ...reading.repositories[0]!, path: '/home/maya/code/api' }] })),
    })
    const draft = draftsOf(client).start()
    await draftActions({ client, host: fakeHost(), cache: makeQueryClient() }).addPath('/home/maya/code/api')
    expect(client.grantWorkspaceFolder).toHaveBeenCalledExactlyOnceWith({ path: '/home/maya/code/api' })
    expect(client.readFolder).toHaveBeenCalledExactlyOnceWith({ grant: 'grant_there' })
    const now = draftsOf(client).get()
    expect(now?.id).toBe(draft.id)
    expect(now?.way).toBe('folder')
    expect(now?.folders.map((folder) => [folder.grant, folder.where])).toEqual([['grant_there', '~/code/api']])
  })

  it('is found among the repositories an older workspace finds, by where it is, where the workspace can’t grant it', async () => {
    const { client } = fakeClient({
      connection: remoteConnection(SOCKET_CALLS.filter((call) => call !== 'GrantWorkspaceFolder')),
      findWorkspaceFolders: vi.fn(async () => ({
        lookedIn: ['~/code'],
        place: { grant: 'grant_code', where: '~/code' },
        repositories: [
          { grant: 'grant_other', name: 'api', where: '~/work/api', branch: 'main', worked: 1_700_000_000_000 },
          { grant: 'grant_found', name: 'api', where: '~/code/api', branch: 'main', worked: 1_690_000_000_000 },
        ],
      })),
      readFolder: vi.fn(async () => reading),
    })
    draftsOf(client).start()
    const actions = draftActions({ client, host: fakeHost(), cache: makeQueryClient() })
    await actions.addPath('/home/maya/code/api')
    expect(client.grantWorkspaceFolder).not.toHaveBeenCalled()
    expect(client.readFolder).toHaveBeenCalledExactlyOnceWith({ grant: 'grant_found' })
    // One it doesn't find is said, to choose there.
    await actions.addPath('/home/maya/elsewhere/site')
    expect(draftsOf(client).get()?.error?.said).toMatch(/site/)
  })
})
