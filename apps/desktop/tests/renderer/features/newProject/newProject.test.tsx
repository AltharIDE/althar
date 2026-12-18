import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import {
  ApiError,
  SOCKET_CALLS,
  type ConnectionList,
  type FolderReading,
  type FoundRepository,
  type HostRepository,
  inkFor,
  type ProjectSummary,
} from '@althar/contracts'

import { newProjectId } from '../../../../src/renderer/data/client'
import { makeQueryClient } from '../../../../src/renderer/data/reads'
import type { FoundRepositories, Host } from '../../../../src/renderer/data/Services'
import { draftActions, draftsOf } from '../../../../src/renderer/features/newProject/draft'
import { unsent } from '../../../../src/renderer/features/elsewhere/unsent'
import { NewProjectView } from '../../../../src/renderer/features/newProject/NewProjectView'
import { useNewProject } from '../../../../src/renderer/features/newProject/useNewProject'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { changesOn, codeHostOf, remoteOf } from '../../../../src/renderer/shared/repositories/remotes'
import {
  connectionList,
  fakeClient,
  fakeHost,
  githubConnection,
  workspaceFolders,
  onLinuxWorkspace,
  project,
  remoteConnection,
} from '../../../fixtures'
import { withServices } from '../../../render'
import { foldersOnWorkspace } from '../../../../src/renderer/data/workspaceConnection'
import { USUAL_LAUNCHER } from '../../../../src/renderer/features/workspaces/useWorkspaces'

/*
 * A new project, in a tab of its own: named on its left, set up on its right.
 * Its code comes in one of three ways: cloned from a code host connected, a
 * folder on this computer (one that isn't a repository yet gets git, and one
 * with no commit its first), or a new repository; a repository only here goes
 * on a connected host as it is made, or stays; its issues go to a tracker or
 * its host's own. Create does each in turn, keeps what each did, and opens
 * the project under the id its mark was drawn from.
 */

const repo = (path: string, remote: string | null, extra: Partial<FoundRepository> = {}): FoundRepository => ({
  path,
  folder: null,
  name: path.split('/').at(-1) ?? path,
  branch: 'main',
  remote,
  commits: true,
  ...extra,
})

const APP = repo('/Users/me/code/northwind/app', 'git@github.com:northwind-co/app.git')
const OPS = repo('/Users/me/code/northwind/ops', 'git@gitlab.com:northwind/ops.git')
const LOCAL = repo('/Users/me/code/tidepool', null)
const UNBORN = repo('/Users/me/code/fresh', null, { commits: false, branch: 'trunk' })

const FOUND: FoundRepositories = {
  lookedIn: ['~/code'],
  repositories: [
    { id: 'f-app', name: 'app', where: '~/code/northwind/app', branch: 'main', worked: Date.now() - 2 * 3_600_000 },
    { id: 'f-tide', name: 'tidepool-old', where: '~/code/tidepool-old', branch: 'main', worked: Date.now() - 86_400_000 },
  ],
}

/** Each grant reads as the folder it stands for. */
const readings: Record<string, FolderReading> = {
  'grant_f-app': { kind: 'repository', name: 'app', repositories: [APP], project: null },
  'grant_f-tide': { kind: 'repository', name: 'tidepool-old', repositories: [repo('/Users/me/code/tidepool-old', null)], project: null },
  grant_ops: { kind: 'repository', name: 'ops', repositories: [OPS], project: null },
  grant_local: { kind: 'repository', name: 'tidepool', repositories: [LOCAL], project: null },
  grant_unborn: { kind: 'repository', name: 'fresh', repositories: [UNBORN], project: null },
  grant_files: { kind: 'folder', name: 'tidepool', repositories: [], project: null, empty: false, path: '/Users/me/code/tidepool' },
  grant_empty: { kind: 'folder', name: 'empty', repositories: [], project: null, empty: true, path: '/Users/me/code/empty' },
  grant_kestrel: {
    kind: 'repository',
    name: 'kestrel',
    repositories: [repo('/Users/me/code/kestrel', null)],
    project: null,
    removed: { id: 'p-removed', name: 'kestrel' },
  },
  grant_halyard: {
    kind: 'repository',
    name: 'gateway',
    repositories: [repo('/Users/me/code/halyard/gateway', null)],
    project: { id: 'p2', name: 'halyard' },
  },
  grant_inside: {
    kind: 'inside',
    name: 'web',
    repositories: [{ ...repo('/Users/me/code/mono', null), folder: 'packages/web' }],
    project: null,
  },
}

/** GitHub connected as you, and Linear: what a person with both has. */
const connected: ConnectionList = {
  ...connectionList,
  connections: [
    githubConnection,
    {
      id: 'lin1',
      product: 'linear',
      name: 'Linear',
      webUrl: 'https://linear.app',
      account: { login: 'you', name: 'You' },
      auth: 'token',
      state: 'ready',
    },
  ],
}

const listed = (path: string, extra: Partial<HostRepository> = {}): HostRepository => ({
  path: path.split('/'),
  description: null,
  private: true,
  pushedAt: new Date(Date.now() - 3_600_000).toISOString(),
  webUrl: `https://github.com/${path}`,
  archived: false,
  ...extra,
})

const HOSTED = [
  listed('charrette/althar', { description: 'Agents that ship' }),
  listed('you/tidepool', { description: 'Tide tables' }),
  listed('charrette/old', { archived: true }),
]

function NewProject({
  onCreated = vi.fn(),
  onOpen = vi.fn(),
  onClose = vi.fn(),
}: {
  onCreated?: (id: string) => void
  onOpen?: (id: string) => void
  onClose?: () => void
}) {
  return <NewProjectView model={useNewProject()} connections={useConnections()} onCreated={onCreated} onOpen={onOpen} onClose={onClose} />
}

/** The tab, opened on a draft of its own, with a client and host that read the folders above. */
const opened = (overrides: Parameters<typeof fakeClient>[0] = {}, host: Parameters<typeof fakeHost>[0] = {}) => {
  const fake = fakeClient({
    readFolder: vi.fn(async ({ grant }: { grant: string }) => readings[grant] ?? readings.grant_ops!),
    listHostRepositories: vi.fn(async () => HOSTED),
    ...overrides,
  })
  const fakes = fakeHost({ findRepositories: vi.fn(async () => FOUND), ...host })
  const drafts = draftsOf(fake.client)
  const draft = drafts.start()
  const onCreated = vi.fn()
  const onOpen = vi.fn()
  const onClose = vi.fn()
  const view = withServices(<NewProject onCreated={onCreated} onOpen={onOpen} onClose={onClose} />, fake.client, fakes)
  return { ...fake, host: fakes, drafts, draft, onCreated, onOpen, onClose, view }
}

const way = (name: RegExp) => within(screen.getByRole('radiogroup', { name: 'Where its code comes from' })).getByRole('radio', { name })
const named = async (name: string) => userEvent.type(screen.getByRole('textbox', { name: 'Name' }), name)
const create = (name: string) => userEvent.click(screen.getByRole('button', { name: new RegExp(`^Create ${name}`) }))

/** A worktree Conductor left in a folder chosen for a new project. */
const LIMA = {
  key: 'worktree:/Users/me/conductor/workspaces/tidepool/lima',
  tool: 'conductor' as const,
  repositoryId: '/Users/me/code/tidepool',
  repository: 'tidepool',
  path: '/Users/me/conductor/workspaces/tidepool/lima',
  branch: 'feature/lima',
  name: 'lima',
  uncommitted: 1,
  unpushed: 0,
  ahead: 1,
  pullRequest: null,
  archived: false,
  lastAt: null,
  conversations: [],
  taskId: null,
}

describe('a new project’s three ways in', () => {
  it('starts on Clone, with each code host to connect where none is, and a folder or a new repository one press away', async () => {
    opened()
    expect(way(/^Clone/).getAttribute('aria-checked')).toBe('true')
    expect(way(/^Clone/).textContent).toContain('From GitHub, GitLab or Bitbucket')
    expect(await screen.findByRole('button', { name: 'Connect GitHub' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Connect GitLab' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Connect Bitbucket' })).toBeTruthy()
    await userEvent.click(way(/^A folder/))
    expect(screen.getByText('Drop a folder here')).toBeTruthy()
    await userEvent.click(way(/^Start empty/))
    expect((screen.getByRole('button', { name: 'Name it first' }) as HTMLButtonElement).disabled).toBe(true)
  })

  it('moves between the ways with the arrow keys, as a radio group does', async () => {
    opened()
    act(() => way(/^Clone/).focus())
    await userEvent.keyboard('{ArrowRight}')
    expect(way(/^A folder/).getAttribute('aria-checked')).toBe('true')
    expect(document.activeElement).toBe(way(/^A folder/))
    await userEvent.keyboard('{ArrowLeft}{ArrowLeft}')
    expect(way(/^Start empty/).getAttribute('aria-checked')).toBe('true')
  })
})

describe('a new project from a folder', () => {
  it('takes one with files and no git, says what Create does, and starts git in it before the project is made', async () => {
    const order: string[] = []
    const { client, draft, onCreated } = opened(
      {
        prepareFolder: vi.fn(async ({ path }: { path?: string }) => {
          order.push('prepare')
          return { did: 'started' as const, path: path ?? '', branch: 'main', files: 3 }
        }),
        openProject: vi.fn(async () => {
          order.push('open')
          return { ...project, id: draft.id }
        }),
      },
      { pickFolders: vi.fn(async () => ['grant_files']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    expect(await screen.findByText('No git yet. It starts on main, with what’s in it as the first commit.')).toBeTruthy()
    expect(screen.getByText('~/code/tidepool')).toBeTruthy()
    expect(screen.getByText('Create starts git in it. Its code stays on this Mac.')).toBeTruthy()
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalledWith(draft.id))
    expect(client.prepareFolder).toHaveBeenCalledWith({ grant: 'grant_files', path: '/Users/me/code/tidepool' })
    expect(client.openProject).toHaveBeenCalledWith({
      grant: 'grant_files',
      name: 'Tidepool',
      projectId: draft.id,
      ink: inkFor(draft.id, ['teal']),
      repositories: [{ grant: 'grant_files', path: '/Users/me/code/tidepool' }],
    })
    expect(order).toEqual(['prepare', 'open'])
    // Nothing connected: nothing put on a host, no tracker set.
    expect(client.publishRepository).not.toHaveBeenCalled()
    expect(client.setProjectTracker).not.toHaveBeenCalled()
  })

  it('says an empty folder gets git with a first commit, and one with no commit gets its first', async () => {
    const pickFolders = vi
      .fn<() => Promise<ReadonlyArray<string>>>()
      .mockResolvedValueOnce(['grant_empty'])
      .mockResolvedValueOnce(['grant_unborn'])
    const { client } = opened({}, { pickFolders })
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    expect(await screen.findByText('Empty. Git starts in it on main, with a first commit.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Add a folder…' }))
    expect(await screen.findByText('Git, with no commits yet. What’s in it becomes the first, on its branch.')).toBeTruthy()
    expect(screen.getByText('Create starts git in it and makes its first commit.')).toBeTruthy()
    await named('Two')
    await create('Two')
    await waitFor(() => expect(client.openProject).toHaveBeenCalled())
    expect(client.prepareFolder).toHaveBeenCalledWith({ grant: 'grant_empty', path: '/Users/me/code/empty' })
    expect(client.prepareFolder).toHaveBeenCalledWith({ grant: 'grant_unborn', path: UNBORN.path })
  })

  it('shows what other tools left in its folders, nothing taken, and brings in what was taken once it is made', async () => {
    const lima = LIMA
    const { client, onCreated } = opened(
      { lookElsewhere: vi.fn(async () => ({ worktrees: [lima], setups: [], conversations: [] })) },
      { pickFolders: vi.fn(async () => ['grant_local']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    const found = await screen.findByRole('region', { name: 'Already under way' })
    expect(client.lookElsewhere).toHaveBeenCalledWith({ grant: 'grant_local' })
    await userEvent.click(within(found).getByRole('button', { name: /^Conductor/ }))
    expect(await screen.findByText('Then bring in 1 worktree.')).toBeTruthy()
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.bringIn).toHaveBeenCalledWith({
      projectId: onCreated.mock.calls[0]?.[0],
      worktrees: [lima.key],
      setups: [],
      conversations: [],
      steps: [],
    })
  })

  it('opens the project at once though bringing in is refused, leaving the project’s conversation to say so', async () => {
    const unhandled: Array<unknown> = []
    const note = (reason: unknown) => unhandled.push(reason)
    process.on('unhandledRejection', note)
    const asked: Array<string> = []
    const { onCreated } = opened(
      {
        lookElsewhere: vi.fn(async () => ({ worktrees: [LIMA], setups: [], conversations: [] })),
        // Not a mock, which would handle what it returns itself: refused, as the runtime gone would.
        bringIn: (input: { readonly projectId: string }) => {
          asked.push(input.projectId)
          return Promise.reject(new Error('The runtime went away.'))
        },
      },
      { pickFolders: vi.fn(async () => ['grant_local']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    const found = await screen.findByRole('region', { name: 'Already under way' })
    await userEvent.click(within(found).getByRole('button', { name: /^Conductor/ }))
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    // Refused, and caught: nothing is left unhandled, and the tab has gone on to the project.
    await waitFor(() => expect(asked).toHaveLength(1))
    await new Promise((settled) => setTimeout(settled, 50))
    process.off('unhandledRejection', note)
    expect(unhandled).toEqual([])
    // The runtime never got it, so the window keeps what was picked, for the project's conversation to say with Try again.
    expect(unsent.of(asked[0] ?? '')).toMatchObject({ names: expect.arrayContaining(['lima']), worktrees: [expect.any(String)] })
    unsent.reset()
  })

  it('says a folder that is a project already, opens that project from there, and makes no second one', async () => {
    const { client, onOpen } = opened({}, { pickFolders: vi.fn(async () => ['grant_halyard']) })
    await named('Again')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    expect(await screen.findByText(/It’s halyard already\./)).toBeTruthy()
    await create('Again')
    expect(await screen.findByText(/gateway is halyard already\./)).toBeTruthy()
    expect(client.openProject).not.toHaveBeenCalled()
    await userEvent.click(screen.getAllByRole('button', { name: 'Open halyard' })[0]!)
    expect(onOpen).toHaveBeenCalledWith('p2')
  })

  it('says a removed project’s folder brings it back before Create, and brings it back as it was: nothing put on a host, its tracker its own', async () => {
    const { client, drafts, onCreated } = opened(
      { listConnections: vi.fn(async () => connected), openProject: vi.fn(async () => ({ ...project, id: 'p-removed' })) },
      { pickFolders: vi.fn(async () => ['grant_kestrel']) },
    )
    await named('Payments')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    // Said at its folder and on the button, before anything is done; nothing to choose of where its code lives or its issues.
    expect(
      await screen.findByText('kestrel was removed from Althar. It comes back as it was, with its own name, colour and settings.'),
    ).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Create Payments/ })).toBeNull()
    expect(screen.queryByRole('radiogroup', { name: 'Where its code lives' })).toBeNull()
    expect(screen.queryByRole('radiogroup', { name: 'Issues' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: /^Bring back kestrel/ }))
    await waitFor(() => expect(onCreated).toHaveBeenCalledWith('p-removed'))
    expect(client.openProject).toHaveBeenCalledWith(expect.objectContaining({ grant: 'grant_kestrel', bringBack: true }))
    // Its tab is the project's, and the next new project starts afresh; it keeps where its code is, and the tracker it had.
    expect(drafts.get()?.made).toBe(true)
    expect(client.publishRepository).not.toHaveBeenCalled()
    expect(client.setProjectTracker).not.toHaveBeenCalled()
  })

  it('makes a new project of a removed project’s folder chosen beside another, as the page says', async () => {
    const { client, draft, onCreated } = opened(
      { openProject: vi.fn(async () => ({ ...project, id: draft.id })) },
      { pickFolders: vi.fn(async () => ['grant_kestrel', 'grant_ops']) },
    )
    await named('Payments')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    expect((await screen.findAllByText('ops')).length).toBeGreaterThan(0)
    expect(screen.queryByText(/was removed from Althar/)).toBeNull()
    await create('Payments')
    await waitFor(() => expect(onCreated).toHaveBeenCalledWith(draft.id))
    expect(client.openProject).toHaveBeenCalledWith(expect.not.objectContaining({ bringBack: true }))
  })

  it('says why a folder can’t be had, with what puts it right: Althar not let in, or one inside a repository', async () => {
    const pickFolders = vi
      .fn<() => Promise<ReadonlyArray<string>>>()
      .mockResolvedValueOnce(['grant_documents'])
      .mockResolvedValue(['grant_inside'])
    const readFolder = vi.fn(async ({ grant }: { grant: string }) => {
      if (grant === 'grant_documents')
        throw new ApiError({
          reason: 'FolderRefused',
          why: 'unreadable',
          message: 'Althar can’t read Documents. Give it access to the folder, then choose it again.',
        })
      return readings[grant] ?? readings.grant_ops!
    })
    const { host } = opened({ readFolder }, { pickFolders })
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    expect(await screen.findByText(/Althar can’t read Documents\./)).toBeTruthy()
    // On a Mac, where it's let in; elsewhere, another folder.
    const access = screen.queryByRole('button', { name: 'Open Privacy & Security' })
    if (access !== null) {
      await userEvent.click(access)
      expect(host.openFolderAccess).toHaveBeenCalled()
      await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    } else await userEvent.click(screen.getByRole('button', { name: 'Choose another folder' }))
    expect(await screen.findByText('That’s a folder inside mono. Add mono itself.')).toBeTruthy()
  })

  it('changes a folder for another, keeping it where the picker is cancelled, and leaves one of several out', async () => {
    const pickFolders = vi
      .fn<() => Promise<ReadonlyArray<string>>>()
      .mockResolvedValueOnce(['grant_local'])
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(['grant_ops'])
      .mockResolvedValueOnce(['grant_f-app'])
    const { drafts } = opened({}, { pickFolders })
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    await waitFor(() => expect(drafts.get()?.folders.map((folder) => folder.name)).toEqual(['tidepool']))
    await userEvent.click(screen.getByRole('button', { name: 'Change' }))
    expect(drafts.get()?.folders.map((folder) => folder.name)).toEqual(['tidepool'])
    await userEvent.click(screen.getByRole('button', { name: 'Change' }))
    await waitFor(() => expect(drafts.get()?.folders.map((folder) => folder.name)).toEqual(['ops']))
    await userEvent.click(screen.getByRole('button', { name: 'Add a folder…' }))
    await waitFor(() => expect(drafts.get()?.folders).toHaveLength(2))
    await userEvent.click(screen.getAllByRole('button', { name: 'Leave out' })[0]!)
    expect(drafts.get()?.folders.map((folder) => folder.name)).toEqual(['app'])
  })

  it('offers what this computer has named like it, each added in a press', async () => {
    const { drafts } = opened()
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    expect(await screen.findByRole('heading', { name: /named like Tidepool/ })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Add tidepool-old' }))
    await waitFor(() => expect(drafts.get()?.folders).toHaveLength(1))
  })
})

describe('where a new project’s code lives', () => {
  it('puts a repository only here on GitHub before the project is made, under the account, named after it, private', async () => {
    const order: string[] = []
    const { client, draft, onCreated } = opened(
      {
        listConnections: vi.fn(async () => connected),
        publishRepository: vi.fn(async (input: { readonly owner: { readonly id: string }; readonly name: string }) => {
          order.push('publish')
          return { remote: `${input.owner.id}/${input.name}`, webUrl: `https://github.com/${input.owner.id}/${input.name}`, branch: 'main' }
        }),
        openProject: vi.fn(async () => {
          order.push('open')
          return { ...project, id: draft.id }
        }),
      },
      { pickFolders: vi.fn(async () => ['grant_local']) },
    )
    await named('Tide Pool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    const code = await screen.findByRole('radiogroup', { name: 'Where its code lives' })
    expect(
      within(code)
        .getByRole('radio', { name: /A new repository on GitHub/ })
        .getAttribute('aria-checked'),
    ).toBe('true')
    await waitFor(() => expect((within(code).getByRole('textbox', { name: 'Name' }) as HTMLInputElement).value).toBe('tide-pool'))
    expect(screen.getByText('Create puts it on GitHub.')).toBeTruthy()
    await create('Tide Pool')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.publishRepository).toHaveBeenCalledWith({
      at: { grant: 'grant_local', path: LOCAL.path },
      connectionId: 'conn1',
      owner: { id: 'ada', name: 'ada', kind: 'user' },
      name: 'tide-pool',
      private: true,
    })
    expect(order).toEqual(['publish', 'open'])
  })

  it('says a name the host has taken at the name, and puts it there under the one given instead, git started once', async () => {
    const publishRepository = vi
      .fn()
      .mockRejectedValueOnce(
        new ApiError({ reason: 'PublishRefused', why: 'taken', message: 'There’s a ada/tidepool on GitHub already. Choose another name.' }),
      )
      .mockResolvedValueOnce({ remote: 'ada/tidepool-2', webUrl: 'https://github.com/ada/tidepool-2', branch: 'main' })
    const { client, onCreated } = opened(
      { listConnections: vi.fn(async () => connected), publishRepository },
      { pickFolders: vi.fn(async () => ['grant_files']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    const code = await screen.findByRole('radiogroup', { name: 'Where its code lives' })
    await waitFor(() => expect(within(code).getByRole('textbox', { name: 'Name' })).toBeTruthy())
    await create('Tidepool')
    const name = within(code).getByRole('textbox', { name: 'Name' })
    await waitFor(() => expect(name.getAttribute('aria-invalid')).toBe('true'))
    expect(within(code).getByText('There’s a ada/tidepool on GitHub already. Choose another name.')).toBeTruthy()
    expect(client.openProject).not.toHaveBeenCalled()
    await userEvent.clear(name)
    await userEvent.type(name, 'tidepool-2')
    expect(name.getAttribute('aria-invalid')).toBeNull()
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.prepareFolder).toHaveBeenCalledTimes(1)
    expect(publishRepository).toHaveBeenLastCalledWith(expect.objectContaining({ name: 'tidepool-2' }))
  })

  it('waits for where it can go on the host, read as Create is pressed, and puts it there', async () => {
    let owners: (list: ReadonlyArray<{ id: string; name: string; kind: 'user' }>) => void = () => undefined
    const listRepositoryOwners = vi.fn(
      () => new Promise<ReadonlyArray<{ id: string; name: string; kind: 'user' }>>((done) => (owners = done)),
    )
    const { client, onCreated } = opened(
      { listConnections: vi.fn(async () => connected), listRepositoryOwners },
      { pickFolders: vi.fn(async () => ['grant_local']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    await screen.findByRole('radiogroup', { name: 'Where its code lives' })
    expect(screen.getByText('Create puts it on GitHub.')).toBeTruthy()
    await create('Tidepool')
    expect(client.openProject).not.toHaveBeenCalled()
    await act(async () => owners([{ id: 'ada', name: 'ada', kind: 'user' }]))
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.publishRepository).toHaveBeenCalledWith(expect.objectContaining({ owner: { id: 'ada', name: 'ada', kind: 'user' } }))
  })

  it('says where it can go couldn’t be read, with a way to read it again, and keeps nothing here in its place', async () => {
    const listRepositoryOwners = vi
      .fn()
      .mockRejectedValueOnce(new Error('offline'))
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValue([{ id: 'ada', name: 'ada', kind: 'user' }])
    const { client } = opened(
      { listConnections: vi.fn(async () => connected), listRepositoryOwners },
      { pickFolders: vi.fn(async () => ['grant_local']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    const code = await screen.findByRole('radiogroup', { name: 'Where its code lives' })
    expect(await within(code).findByText(/Where it can go on GitHub couldn’t be read\./)).toBeTruthy()
    await create('Tidepool')
    expect(await within(code).findByText('Where it can go couldn’t be read. Try again.')).toBeTruthy()
    expect(client.publishRepository).not.toHaveBeenCalled()
    expect(client.openProject).not.toHaveBeenCalled()
    await userEvent.clear(within(code).getByRole('textbox', { name: 'Name' }))
    await userEvent.type(within(code).getByRole('textbox', { name: 'Name' }), 'tidepool')
    await userEvent.click(within(code).getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect((within(code).getByRole('textbox', { name: 'Name' }) as HTMLInputElement).value).toBe('tidepool'))
    await waitFor(() => expect(within(code).queryByRole('button', { name: 'Try again' })).toBeNull())
  })

  it('asks for a name on the host before anything is done, where it was emptied', async () => {
    const { client } = opened({ listConnections: vi.fn(async () => connected) }, { pickFolders: vi.fn(async () => ['grant_files']) })
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    const code = await screen.findByRole('radiogroup', { name: 'Where its code lives' })
    await waitFor(() => expect(within(code).getByRole('textbox', { name: 'Name' })).toBeTruthy())
    await userEvent.clear(within(code).getByRole('textbox', { name: 'Name' }))
    await create('Tidepool')
    expect(await within(code).findByText('Give it a name.')).toBeTruthy()
    expect(client.prepareFolder).not.toHaveBeenCalled()
    expect(client.publishRepository).not.toHaveBeenCalled()
    expect(client.openProject).not.toHaveBeenCalled()
  })

  it('stays only here where the person says, put on nothing', async () => {
    const { client, onCreated } = opened(
      { listConnections: vi.fn(async () => connected) },
      { pickFolders: vi.fn(async () => ['grant_local']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    const code = await screen.findByRole('radiogroup', { name: 'Where its code lives' })
    await userEvent.click(within(code).getByRole('radio', { name: /Only on this Mac/ }))
    expect(screen.queryByText(/puts it on GitHub/)).toBeNull()
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.publishRepository).not.toHaveBeenCalled()
  })
})

describe('a new project whose repository brings agent settings', () => {
  const SETTINGS = [
    {
      repositoryId: 'rb_1',
      name: 'tidepool',
      files: [
        {
          agent: 'claude-code' as const,
          agentName: 'Claude Code',
          file: '.claude/settings.json',
          hash: 'h1',
          runs: [
            { file: '.claude/settings.json', key: 'hooks.PreToolUse[0].hooks[0]', when: 'Before a tool (Bash)', command: './guard.sh' },
          ],
          trusted: null,
          changed: false,
          loadsAnyway: false,
        },
      ],
    },
  ]

  it('asks, once made, whether to trust what they run, and opens the project with the answer', async () => {
    const { client, draft, onCreated } = opened(
      { getAgentSettings: vi.fn(async () => SETTINGS), openProject: vi.fn(async () => ({ ...project, id: draft.id })) },
      { pickFolders: vi.fn(async () => ['grant_files']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    await screen.findByText('~/code/tidepool')
    await create('Tidepool')
    expect(await screen.findByRole('heading', { name: 'Before Tidepool’s agents start' })).toBeTruthy()
    expect(screen.getByText('./guard.sh')).toBeTruthy()
    expect(screen.getByText('Before a tool (Bash)')).toBeTruthy()
    expect(onCreated).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Trust these settings' }))
    expect(onCreated).toHaveBeenCalledWith(draft.id)
    await waitFor(() =>
      expect(client.decideAgentSettings).toHaveBeenCalledWith({
        projectId: draft.id,
        repositoryId: 'rb_1',
        trusted: true,
        files: SETTINGS[0]?.files,
      }),
    )
  })

  it('opens the project only once the answer is saved, and asks again, saying why, where it wasn’t', async () => {
    let fails = true
    const { client, draft, onCreated } = opened(
      {
        getAgentSettings: vi.fn(async () => SETTINGS),
        openProject: vi.fn(async () => ({ ...project, id: draft.id })),
        decideAgentSettings: vi.fn(async () => {
          if (fails) throw new Error('The runtime is busy.')
        }),
      },
      { pickFolders: vi.fn(async () => ['grant_files']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    await screen.findByText('~/code/tidepool')
    await create('Tidepool')
    await userEvent.click(await screen.findByRole('button', { name: 'Run without them' }))
    expect(await screen.findByText(/Althar's runtime didn't answer/)).toBeTruthy()
    expect(onCreated).not.toHaveBeenCalled()
    fails = false
    await userEvent.click(screen.getByRole('button', { name: 'Run without them' }))
    await waitFor(() => expect(onCreated).toHaveBeenCalledWith(draft.id))
    expect(client.decideAgentSettings).toHaveBeenCalledTimes(2)
  })

  it('says where what they run couldn’t be read, rather than ask nothing, and asks once read', async () => {
    let fails = true
    const { draft, onCreated } = opened(
      {
        getAgentSettings: vi.fn(async () => {
          if (fails) throw new Error('The runtime didn’t answer.')
          return SETTINGS
        }),
        openProject: vi.fn(async () => ({ ...project, id: draft.id })),
      },
      { pickFolders: vi.fn(async () => ['grant_files']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    await screen.findByText('~/code/tidepool')
    await create('Tidepool')
    expect(await screen.findByText(/Althar's runtime didn't answer/)).toBeTruthy()
    expect(onCreated).not.toHaveBeenCalled()
    fails = false
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('./guard.sh')).toBeTruthy()
    expect(onCreated).not.toHaveBeenCalled()
  })

  it('asks nothing of a repository without any', async () => {
    const { client, draft, onCreated } = opened(
      { openProject: vi.fn(async () => ({ ...project, id: draft.id })) },
      { pickFolders: vi.fn(async () => ['grant_files']) },
    )
    await named('Tidepool')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    await screen.findByText('~/code/tidepool')
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalledWith(draft.id))
    expect(screen.queryByRole('button', { name: 'Trust these settings' })).toBeNull()
    expect(client.decideAgentSettings).not.toHaveBeenCalled()
  })
})

describe('a new project cloned from its host', () => {
  it('lists your repositories, those named like it first and the archived last, and clones the one chosen where you keep code', async () => {
    const order: string[] = []
    const { client, host, draft, onCreated } = opened({
      listConnections: vi.fn(async () => connected),
      cloneRepository: vi.fn(async () => {
        order.push('clone')
        return { grant: 'grant_tidepool', path: '/Users/me/code/tidepool' }
      }),
      // An empty repository clones too: made ready, it gets a first commit to branch from.
      prepareFolder: vi.fn(async ({ path }: { path?: string }) => {
        order.push('prepare')
        return { did: 'committed' as const, path: path ?? '', branch: 'main', files: 0 }
      }),
      openProject: vi.fn(async () => {
        order.push('open')
        return { ...project, id: draft.id }
      }),
    })
    await named('Tidepool')
    const rows = await screen.findAllByRole('button', { name: /^Clone [a-z]/ })
    expect(rows.map((row) => row.getAttribute('aria-label'))).toEqual([
      'Clone you/tidepool',
      'Clone charrette/althar',
      'Clone charrette/old',
    ])
    expect(within(rows[0]!).getByText('Named like the project')).toBeTruthy()
    // One archived clones too: found by its name, and said so.
    expect(within(rows[2]!).getByText('Archived')).toBeTruthy()
    await userEvent.click(rows[0]!)
    expect(screen.getByRole('button', { name: 'Chosen you/tidepool' })).toBeTruthy()
    expect(await screen.findByText('Into ~/code')).toBeTruthy()
    expect(screen.getByText('On GitHub, at you/tidepool. Tasks open pull requests there.')).toBeTruthy()
    expect(screen.getByText('Create clones you/tidepool.')).toBeTruthy()
    // Linear is connected, so its issues go there unless the person says; its own on GitHub are one press away.
    const issues = screen.getByRole('radiogroup', { name: 'Issues' })
    expect(
      within(issues)
        .getByRole('radio', { name: /^Linear/ })
        .getAttribute('aria-checked'),
    ).toBe('true')
    await userEvent.click(within(issues).getByRole('radio', { name: /^GitHub Issues/ }))
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(host.clonePlace).toHaveBeenCalled()
    expect(client.cloneRepository).toHaveBeenCalledWith({ grant: 'grant_code', from: { connectionId: 'conn1', path: ['you', 'tidepool'] } })
    expect(client.openProject).toHaveBeenCalledWith(
      expect.objectContaining({ grant: 'grant_tidepool', repositories: [{ grant: 'grant_tidepool', path: '/Users/me/code/tidepool' }] }),
    )
    expect(client.setProjectTracker).toHaveBeenCalledWith({
      projectId: draft.id,
      tracker: {
        connectionId: 'conn1',
        container: { id: 'you/tidepool', name: 'you/tidepool' },
      },
    })
    expect(client.prepareFolder).toHaveBeenCalledWith({ grant: 'grant_tidepool', path: '/Users/me/code/tidepool' })
    expect(order).toEqual(['clone', 'prepare', 'open'])
  })

  it('adds one of its name on this computer in its place only where it is the same repository on the same host', async () => {
    const tidepool = { id: 'f-tidepool', name: 'tidepool', where: '~/code/tidepool', branch: 'main', worked: Date.now() }
    for (const [remote, reused] of [
      ['git@gitlab.com:you/tidepool.git', false],
      ['git@github.com:You/Tidepool.git', true],
    ] as const) {
      const readFolder = vi.fn(async ({ grant }: { grant: string }) =>
        grant === 'grant_f-tidepool'
          ? { kind: 'repository' as const, name: 'tidepool', repositories: [repo('/Users/me/code/tidepool', remote)], project: null }
          : (readings[grant] ?? readings.grant_ops!),
      )
      const { client, onCreated, view } = opened(
        { listConnections: vi.fn(async () => connected), readFolder },
        { findRepositories: vi.fn(async () => ({ lookedIn: ['~/code'], repositories: [tidepool] })) },
      )
      await named('Tidepool')
      // Of its name here, it is offered as added; which it is, is known once it is read, as it is made.
      await userEvent.click(await screen.findByRole('button', { name: 'Add you/tidepool' }))
      await create('Tidepool')
      await waitFor(() => expect(onCreated).toHaveBeenCalled())
      expect(client.cloneRepository).toHaveBeenCalledTimes(reused ? 0 : 1)
      view.unmount()
    }
  })

  it('clones once: the project not made, Create again opens what was cloned', async () => {
    const openProject = vi
      .fn()
      .mockRejectedValueOnce(new ApiError({ reason: 'GitFailed', message: 'Git couldn’t read it.' }))
      .mockResolvedValueOnce(project)
    const { client, onCreated } = opened({ listConnections: vi.fn(async () => connected), openProject })
    await named('Tidepool')
    await userEvent.click(await screen.findByRole('button', { name: 'Clone you/tidepool' }))
    await create('Tidepool')
    expect(await screen.findByText('Git couldn’t read it.')).toBeTruthy()
    await create('Tidepool')
    await waitFor(() => expect(openProject).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.cloneRepository).toHaveBeenCalledTimes(1)
  })

  it('asks where it goes where there is nowhere usual, and makes nothing when the person cancels', async () => {
    const { client } = opened(
      { listConnections: vi.fn(async () => connected) },
      { clonePlace: vi.fn(async () => null), pickClonePlace: vi.fn(async () => null) },
    )
    await named('Tidepool')
    await userEvent.click(await screen.findByRole('button', { name: 'Clone you/tidepool' }))
    expect(await screen.findByRole('button', { name: 'Choose where it goes' })).toBeTruthy()
    await create('Tidepool')
    await waitFor(() => expect(screen.getByRole('button', { name: /^Create Tidepool/ }).getAttribute('aria-busy')).toBeNull())
    expect(client.cloneRepository).not.toHaveBeenCalled()
    expect(client.openProject).not.toHaveBeenCalled()
  })

  it('says a group’s single sign-on stops it, with where to sign in', async () => {
    const cloneRepository = vi.fn(async () =>
      Promise.reject(
        new ApiError({
          reason: 'CloneRefused',
          why: 'sso',
          detail: 'https://github.com/orgs/charrette/sso',
          message: 'GitHub wants you signed in to its organization’s single sign-on before charrette/althar can be cloned.',
        }),
      ),
    )
    opened({ listConnections: vi.fn(async () => connected), cloneRepository })
    await named('Althar')
    await userEvent.click(await screen.findByRole('button', { name: 'Clone charrette/althar' }))
    await create('Althar')
    expect(await screen.findByText(/wants you signed in to its organization’s single sign-on/)).toBeTruthy()
    expect(screen.getByRole('link', { name: 'Sign in' }).getAttribute('href')).toBe('https://github.com/orgs/charrette/sso')
  })

  it('clones a URL pasted, with the person’s own git where no connection reaches its host', async () => {
    const { client } = opened({ listConnections: vi.fn(async () => connected) })
    await named('Elsewhere')
    const find = await screen.findByRole('searchbox', { name: 'Find a repository, or paste its URL' })
    await userEvent.type(find, 'https://gitlab.com/someone/elsewhere.git')
    await userEvent.click(await screen.findByRole('button', { name: 'Clone someone/elsewhere' }))
    await create('Elsewhere')
    await waitFor(() =>
      expect(client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_code',
        from: { url: 'https://gitlab.com/someone/elsewhere.git' },
      }),
    )
  })

  it('clones several chosen, each into where you keep code, and makes the project of them all; one pressed again is left out', async () => {
    const { client, onCreated } = opened({ listConnections: vi.fn(async () => connected) })
    await named('Tidepool')
    await userEvent.click(await screen.findByRole('button', { name: 'Clone you/tidepool' }))
    await userEvent.click(screen.getByRole('button', { name: 'Clone charrette/althar' }))
    expect(screen.getByRole('button', { name: 'Chosen you/tidepool' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Chosen charrette/althar' })).toBeTruthy()
    expect(screen.getByText('On GitHub, at you/tidepool and charrette/althar. Tasks open pull requests there.')).toBeTruthy()
    expect(screen.getByText('Create clones you/tidepool and charrette/althar.')).toBeTruthy()
    // Found again by searching, it stays chosen; pressed again, it is left out.
    await userEvent.type(screen.getByRole('searchbox', { name: 'Find a repository, or paste its URL' }), 'alth')
    await userEvent.click(screen.getByRole('button', { name: 'Chosen charrette/althar' }))
    expect(screen.getByText('Create clones you/tidepool.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Clone charrette/althar' }))
    await create('Tidepool')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(vi.mocked(client.cloneRepository).mock.calls).toEqual([
      [{ grant: 'grant_code', from: { connectionId: 'conn1', path: ['you', 'tidepool'] } }],
      [{ grant: 'grant_code', from: { connectionId: 'conn1', path: ['charrette', 'althar'] } }],
    ])
    expect(client.openProject).toHaveBeenCalledWith(
      expect.objectContaining({
        grant: 'grant_tidepool',
        repositories: [
          { grant: 'grant_tidepool', path: '/Users/ada/code/tidepool' },
          { grant: 'grant_althar', path: '/Users/ada/code/althar' },
        ],
      }),
    )
  })

  it('finds one archived on its host, not on this computer, by its name, and clones it', async () => {
    const { client, onCreated } = opened({ listConnections: vi.fn(async () => connected) })
    await named('Old')
    await userEvent.type(await screen.findByRole('searchbox', { name: 'Find a repository, or paste its URL' }), 'charrette/old')
    const row = await screen.findByRole('button', { name: 'Clone charrette/old' })
    expect(within(row).getByText('Archived')).toBeTruthy()
    await userEvent.click(row)
    await create('Old')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.cloneRepository).toHaveBeenCalledWith({
      grant: 'grant_code',
      from: { connectionId: 'conn1', path: ['charrette', 'old'] },
    })
  })

  it('says a token lists only the repositories it was given, opens where it is given more, and reads them again once back', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    const url = 'https://github.com/settings/personal-access-tokens'
    const readHostReach = vi
      .fn()
      .mockResolvedValueOnce({ limited: { by: 'token', url, owner: null } })
      .mockResolvedValue({ limited: null })
    const listHostRepositories = vi
      .fn()
      .mockResolvedValueOnce([listed('you/tidepool')])
      .mockResolvedValue(HOSTED)
    opened({ listConnections: vi.fn(async () => connected), listHostRepositories, readHostReach })
    expect(await screen.findByText('Only the repositories your GitHub token was given are listed.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Clone charrette/althar' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Give it more' }))
    expect(open).toHaveBeenCalledWith(url, '_blank')
    window.dispatchEvent(new Event('focus'))
    expect(await screen.findByRole('button', { name: 'Clone charrette/althar' })).toBeTruthy()
    await waitFor(() => expect(screen.queryByText(/token was given/)).toBeNull())
    open.mockRestore()
  })

  it('says an app installed on only some lists only those, and nothing where the host lists all it has', async () => {
    const readHostReach = vi.fn(async () => ({
      limited: { by: 'app' as const, url: 'https://github.com/settings/installations', owner: null },
    }))
    const at = opened({ listConnections: vi.fn(async () => connected), readHostReach })
    expect(await screen.findByText('Only the repositories Althar’s GitHub app is installed on are listed.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Install it on more' })).toBeTruthy()
    at.view.unmount()
    opened({ listConnections: vi.fn(async () => connected) })
    expect(await screen.findByRole('button', { name: 'Clone you/tidepool' })).toBeTruthy()
    expect(screen.queryByText(/are listed\./)).toBeNull()
  })

  it('says a host’s repositories couldn’t be read, with a way to read them again', async () => {
    const listHostRepositories = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(HOSTED)
    opened({ listConnections: vi.fn(async () => connected), listHostRepositories })
    expect(await screen.findByText(/GitHub’s repositories couldn’t be read\./)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByRole('button', { name: 'Clone you/tidepool' })).toBeTruthy()
  })
})

describe('a new project that starts from nothing', () => {
  it('places a new repository named after it where the person chooses, and makes it once, as the project is', async () => {
    const openProject = vi
      .fn()
      .mockRejectedValueOnce(new ApiError({ reason: 'GitFailed', message: 'No.' }))
      .mockResolvedValueOnce(project)
    const { client, host, onCreated } = opened({ openProject }, { pickPlace: vi.fn(async () => 'grant_code') })
    await named('Northwind Ops')
    await userEvent.click(way(/^Start empty/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose where it goes…' }))
    expect(host.pickPlace).toHaveBeenCalledWith('Northwind Ops')
    expect(await screen.findByText('A new repository, on main')).toBeTruthy()
    await create('Northwind Ops')
    expect(await screen.findByText('No.')).toBeTruthy()
    await create('Northwind Ops')
    await waitFor(() => expect(onCreated).toHaveBeenCalled())
    expect(client.makeRepository).toHaveBeenCalledTimes(1)
  })
})

describe('a new project’s tab', () => {
  it('closes with Escape, and opens nothing when its tab closed while it was being made', async () => {
    let made: (summary: ProjectSummary) => void = () => undefined
    const openProject = vi.fn(() => new Promise<ProjectSummary>((resolve) => (made = resolve)))
    const { drafts, onCreated, onClose } = opened({ openProject }, { pickFolders: vi.fn(async () => ['grant_ops']) })
    await named('Northwind')
    await userEvent.click(way(/^A folder/))
    await userEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }))
    await waitFor(() => expect(drafts.get()?.folders).toHaveLength(1))
    await create('Northwind')
    // Being made, Escape doesn't leave it; closing its tab does.
    await userEvent.keyboard('{Escape}')
    expect(onClose).not.toHaveBeenCalled()
    act(() => drafts.end())
    await act(async () => made(project))
    expect(onCreated).not.toHaveBeenCalled()
  })

  it('keeps each folder to the draft it was added to, and waits for one still being granted before it is made', async () => {
    let grant: (granted: string | null) => void = () => undefined
    const grantDropped = vi.fn(() => new Promise<string | null>((resolve) => (grant = resolve)))
    const { drafts, draft, client } = opened({}, { grantDropped })
    act(() => drafts.change(draft.id, (now) => ({ ...now, name: 'Northwind', way: 'folder' })))
    const actions = draftActions({ client, host: fakeHost({ grantDropped }), cache: makeQueryClient() })
    const dropped = actions.drop([new File([], 'ops')])
    expect(drafts.get()?.reading).toHaveLength(1)
    expect(await actions.create('clay', { publish: null, tracker: null })).toBeNull()
    expect(client.openProject).not.toHaveBeenCalled()
    act(() => drafts.end())
    act(() => void drafts.start())
    await act(async () => {
      grant('grant_ops')
      await dropped
    })
    expect(drafts.get()?.folders).toEqual([])
    expect(drafts.get()?.reading).toEqual([])
  })

  it('is nothing once it is closed', () => {
    const { drafts, view } = opened()
    act(() => drafts.end())
    expect(view.container.textContent).toBe('')
  })
})

describe('a new project’s id', () => {
  it('is a project id as the runtime makes them', () => {
    expect(newProjectId()).not.toBe(newProjectId())
  })
})
describe('where code is hosted', () => {
  it('reads a remote, by its host and its path there', () => {
    expect(remoteOf('git@github.com:northwind-co/app.git')).toEqual({ host: 'github.com', path: 'northwind-co/app' })
    expect(remoteOf('ssh://git@gitlab.example.com:22/group/sub/repo')).toEqual({ host: 'gitlab.example.com', path: 'group/sub/repo' })
    expect(remoteOf('https://GitHub.com/a/b')).toEqual({ host: 'github.com', path: 'a/b' })
    expect(remoteOf('/srv/git/repo.git')).toBeNull()
    expect(remoteOf('file:///srv/git/a/b')).toBeNull()
    expect(remoteOf('https://exa mple')).toBeNull()
    expect(remoteOf('git@github.com:repo')).toBeNull()
    // Escapes that don't read are kept as written.
    expect(remoteOf('https://github.com/acme/app%ZZ.git')).toEqual({ host: 'github.com', path: 'acme/app%ZZ' })
  })

  it('knows the host as connected, as a hosted service, or by its name', () => {
    const github = remoteOf('git@github.com:a/b.git')!
    expect(codeHostOf(github, { ...connectionList, connections: [githubConnection] })).toEqual({
      product: 'github',
      name: 'GitHub',
      account: 'you',
    })
    expect(codeHostOf(github, { ...connectionList, connections: [{ ...githubConnection, state: 'reauth_required' }] })).toEqual({
      product: 'github',
      name: 'GitHub',
      account: null,
    })
    expect(codeHostOf(github, null)).toEqual({ product: 'github', name: 'GitHub', account: null })
    expect(codeHostOf(remoteOf('git@bitbucket.org:a/b.git')!, null)).toEqual({
      product: 'bitbucket_cloud',
      name: 'Bitbucket',
      account: null,
    })
    expect(codeHostOf(remoteOf('git@git.acme.dev:a/b.git')!, connectionList)).toEqual({
      product: null,
      name: 'git.acme.dev',
      account: null,
    })
    expect([changesOn('gitlab'), changesOn('github'), changesOn(null)]).toEqual(['merge requests', 'pull requests', 'pull requests'])
  })
})

describe('a new project on a workspace on another computer', () => {
  const SITE = repo('/home/althar/code/site', 'git@github.com:acme/site.git')
  /** What the workspace refuses this window, as it does a socket: putting a repository on a host, and a project's tracker. */
  const refused = () =>
    vi.fn(async () => {
      throw new ApiError({ reason: 'PersonRequired', message: 'This workspace doesn’t take that from this connection yet.' })
    })
  /** The page, in a window on a workspace on another computer: its folders the workspace's own, as the window makes them. */
  const onHome = (
    overrides: Parameters<typeof fakeClient>[0] = {},
    calls: ReadonlyArray<string> | null = SOCKET_CALLS,
    host: Host = fakeHost(),
  ) => {
    const fake = fakeClient({
      connection: remoteConnection(calls),
      readFolder: vi.fn(async ({ grant }: { grant: string }) =>
        grant === 'grant_site' ? { kind: 'repository' as const, name: 'site', repositories: [SITE], project: null } : readings.grant_ops!,
      ),
      publishRepository: refused(),
      listRepositoryOwners: refused(),
      setProjectTracker: refused(),
      listContainers: refused(),
      ...overrides,
    })
    const onCreated = vi.fn()
    draftsOf(fake.client).start()
    withServices(
      <NewProject onCreated={onCreated} onOpen={vi.fn()} onClose={vi.fn()} />,
      fake.client,
      foldersOnWorkspace(host, fake.client),
    )
    return { ...fake, host, onCreated }
  }

  it('clones one of this Mac’s projects there by its address, with the code hosts it has none of offered to connect there', async () => {
    const { workspaces } = onLinuxWorkspace('runner-1')
    const local = {
      live: true,
      list: [
        {
          id: 'p_here',
          name: 'Site',
          ink: 'teal',
          working: 0,
          yours: 0,
          remotes: [{ url: 'https://github.com/acme/site', product: 'github', host: 'github.com', path: 'acme/site' }],
        },
      ],
    }
    const host = {
      ...fakeHost(),
      workspaces: { ...workspaces, overview: vi.fn(async () => ({ ...(await workspaces.overview()), projects: { local } })) },
    }
    const at = onHome(
      { listConnections: vi.fn(async () => ({ ...connectionList, connections: [] })) },
      SOCKET_CALLS,
      host as unknown as Host,
    )
    // Clone says where from, rather than a bare From.
    expect(way(/^Clone/).textContent).toContain('From GitHub, GitLab or Bitbucket')
    const row = await screen.findByRole('button', { name: 'Clone acme/site' })
    expect(within(row).getByText('On this Mac')).toBeTruthy()
    // The hosts it isn't connected to, there to connect beside it.
    await userEvent.click(screen.getByRole('button', { name: 'Connect' }))
    expect(await screen.findByRole('menuitem', { name: 'GitHub' })).toBeTruthy()
    await userEvent.keyboard('{Escape}')
    await userEvent.click(row)
    await create('Site')
    await waitFor(() =>
      expect(at.client.cloneRepository).toHaveBeenCalledWith({ grant: 'grant_code', from: { url: 'https://github.com/acme/site' } }),
    )
  })

  it('lists every repository the workspace’s connection reaches, several cloned there at once, and says where its token reaches only some', async () => {
    const readHostReach = vi.fn(async () => ({
      limited: { by: 'token' as const, url: 'https://github.com/settings/personal-access-tokens', owner: 'ada' },
    }))
    const at = onHome({ listConnections: vi.fn(async () => connected), listHostRepositories: vi.fn(async () => HOSTED), readHostReach })
    await userEvent.click(await screen.findByRole('button', { name: 'Clone you/tidepool' }))
    await userEvent.click(screen.getByRole('button', { name: 'Clone charrette/althar' }))
    expect(screen.getByText('Your GitHub token reaches only what it was given of ada’s repositories.')).toBeTruthy()
    await create('Tidepool')
    await waitFor(() => expect(at.client.cloneRepository).toHaveBeenCalledTimes(2))
    expect(at.client.cloneRepository).toHaveBeenLastCalledWith({
      grant: 'grant_code',
      from: { connectionId: 'conn1', path: ['charrette', 'althar'] },
    })
  })

  it('asks an older workspace, which can’t say what its connection leaves out, only for its repositories', async () => {
    const readHostReach = vi.fn(async () => ({ limited: null }))
    onHome(
      { listConnections: vi.fn(async () => connected), listHostRepositories: vi.fn(async () => HOSTED), readHostReach },
      SOCKET_CALLS.filter((call) => call !== 'ReadHostReach'),
    )
    expect(await screen.findByRole('button', { name: 'Clone you/tidepool' })).toBeTruthy()
    expect(readHostReach).not.toHaveBeenCalled()
  })

  it('clones a Bitbucket Data Center project of this Mac’s through the workspace’s own connection to that server, and offers none it can’t reach', async () => {
    const { workspaces } = onLinuxWorkspace('runner-1')
    const remotes = [
      {
        url: 'https://git.acme.com/bitbucket/projects/PLAT/repos/site/browse',
        product: 'bitbucket_dc',
        host: 'git.acme.com',
        path: 'PLAT/site',
      },
      { url: 'https://code.other.com/projects/OPS/repos/infra/browse', product: 'bitbucket_dc', host: 'code.other.com', path: 'OPS/infra' },
    ]
    const local = { live: true, list: [{ id: 'p_here', name: 'Site', ink: 'teal', working: 0, yours: 0, remotes }] }
    const host = {
      ...fakeHost(),
      workspaces: { ...workspaces, overview: vi.fn(async () => ({ ...(await workspaces.overview()), projects: { local } })) },
    }
    const server = {
      ...githubConnection,
      id: 'conn_dc',
      product: 'bitbucket_dc' as const,
      name: 'Bitbucket',
      webUrl: 'https://git.acme.com/bitbucket',
    }
    // Jira on the same server, at a base path of its own, listed first: it's no code host, and isn't taken for one.
    const jira = { ...githubConnection, id: 'conn_jira', product: 'jira_dc' as const, name: 'Jira', webUrl: 'https://git.acme.com/jira' }
    const at = onHome(
      {
        listConnections: vi.fn(async () => ({ ...connectionList, connections: [jira, server] })),
        listHostRepositories: vi.fn(async () => []),
      },
      SOCKET_CALLS,
      host as unknown as Host,
    )
    const row = await screen.findByRole('button', { name: 'Clone PLAT/site' })
    // Its page isn't its git address, and the workspace isn't connected to the other server: that one isn't offered.
    expect(screen.queryByRole('button', { name: 'Clone OPS/infra' })).toBeNull()
    await userEvent.click(row)
    await create('Site')
    await waitFor(() =>
      expect(at.client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_code',
        from: { connectionId: 'conn_dc', path: ['PLAT', 'site'] },
      }),
    )
  })

  it('offers no Bitbucket Data Center project of this Mac’s where the workspace has only a Jira on that server', async () => {
    const { workspaces } = onLinuxWorkspace('runner-1')
    const remotes = [
      {
        url: 'https://git.acme.com/bitbucket/projects/PLAT/repos/site/browse',
        product: 'bitbucket_dc',
        host: 'git.acme.com',
        path: 'PLAT/site',
      },
      { url: 'https://github.com/acme/web', product: 'github', host: 'github.com', path: 'acme/web' },
    ]
    const local = { live: true, list: [{ id: 'p_here', name: 'Site', ink: 'teal', working: 0, yours: 0, remotes }] }
    const host = {
      ...fakeHost(),
      workspaces: { ...workspaces, overview: vi.fn(async () => ({ ...(await workspaces.overview()), projects: { local } })) },
    }
    const jira = { ...githubConnection, id: 'conn_jira', product: 'jira_dc' as const, name: 'Jira', webUrl: 'https://git.acme.com/jira' }
    onHome({ listConnections: vi.fn(async () => ({ ...connectionList, connections: [jira] })) }, SOCKET_CALLS, host as unknown as Host)
    expect(await screen.findByRole('button', { name: 'Clone acme/web' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Clone PLAT/site' })).toBeNull()
  })

  it('says which of the workspace’s own repositories are this Mac’s too, once each, and clones one through the workspace’s connection', async () => {
    const { workspaces } = onLinuxWorkspace('runner-1')
    const site = { url: 'https://github.com/acme/harbor', product: 'github', host: 'github.com', path: 'acme/harbor' }
    const local = {
      live: true,
      list: [
        // On a host Althar doesn't know: not offered.
        {
          id: 'p_here',
          name: 'Harbor',
          ink: 'teal',
          working: 0,
          yours: 0,
          remotes: [site, { ...site, product: 'gitea', path: 'acme/forge' }],
        },
        // Another of this Mac's projects with the same repository: offered once.
        { id: 'p_copy', name: 'Harbor copy', ink: 'sky', working: 0, yours: 0, remotes: [{ ...site, path: 'ACME/Harbor' }] },
      ],
    }
    const host = {
      ...fakeHost(),
      workspaces: { ...workspaces, overview: vi.fn(async () => ({ ...(await workspaces.overview()), projects: { local } })) },
    }
    const at = onHome(
      {
        listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection] })),
        listHostRepositories: vi.fn(async () => [listed('acme/harbor'), listed('acme/docs')]),
      },
      SOCKET_CALLS,
      host as unknown as Host,
    )
    // The workspace's own listing of it, once that's read, says it's this Mac's too, and is the one row of it.
    const docs = await screen.findByRole('button', { name: 'Clone acme/docs' })
    const row = screen.getByRole('button', { name: 'Clone acme/harbor' })
    expect(within(row).getByText('On this Mac')).toBeTruthy()
    expect(screen.getAllByRole('button', { name: /^Clone acme\/harbor$/i })).toHaveLength(1)
    expect(within(docs).queryByText('On this Mac')).toBeNull()
    expect(screen.queryByRole('button', { name: /forge/ })).toBeNull()
    await userEvent.click(row)
    await create('Harbor')
    await waitFor(() =>
      expect(at.client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_code',
        from: { connectionId: 'conn1', path: ['acme', 'harbor'] },
      }),
    )
  })

  /**
   * Two Bitbucket Data Center servers on one host, the other listed first: beside this Mac's at /bitbucket, or at the host's
   * root, which this Mac's page is under too.
   */
  const LAYOUTS = [
    { layout: 'side by side', other: { id: 'conn_mirror', name: 'Mirror', base: '/mirror' } },
    { layout: 'one at the root, the other under it', other: { id: 'conn_root', name: 'Root', base: '' } },
  ]
  const twoServers = (other: (typeof LAYOUTS)[number]['other'], onMac: ReadonlyArray<string>, listing: ReadonlyArray<HostRepository>) => {
    const { workspaces } = onLinuxWorkspace('runner-1')
    const remotes = onMac.map((base) => ({
      url: `https://git.acme.com${base}/projects/PLAT/repos/tide/browse`,
      product: 'bitbucket_dc',
      host: 'git.acme.com',
      path: 'PLAT/tide',
    }))
    const local = { live: true, list: [{ id: 'p_here', name: 'Tide', ink: 'teal', working: 0, yours: 0, remotes }] }
    const host = {
      ...fakeHost(),
      workspaces: { ...workspaces, overview: vi.fn(async () => ({ ...(await workspaces.overview()), projects: { local } })) },
    }
    const server = ({ id, name, base }: { id: string; name: string; base: string }) => ({
      ...githubConnection,
      id,
      product: 'bitbucket_dc' as const,
      name,
      webUrl: `https://git.acme.com${base}`,
    })
    return onHome(
      {
        listConnections: vi.fn(async () => ({
          ...connectionList,
          connections: [server(other), server({ id: 'conn_dc', name: 'Bitbucket', base: '/bitbucket' })],
        })),
        listHostRepositories: vi.fn(async () => listing),
      },
      SOCKET_CALLS,
      host as unknown as Host,
    )
  }

  it.each(LAYOUTS)('says which of two servers’ repositories of one path is this Mac’s, $layout, and clones that one', async ({ other }) => {
    const at = twoServers(other, ['/bitbucket'], [listed('PLAT/tide')])
    await waitFor(() => expect(screen.getAllByRole('button', { name: 'Clone PLAT/tide' })).toHaveLength(2))
    // The other server's, listed first, is another repository: not this Mac's.
    const mine = screen.getAllByRole('button', { name: 'Clone PLAT/tide' }).filter((row) => within(row).queryByText('On this Mac'))
    expect(mine).toHaveLength(1)
    await userEvent.click(mine[0]!)
    await create('Tide')
    await waitFor(() =>
      expect(at.client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_code',
        from: { connectionId: 'conn_dc', path: ['PLAT', 'tide'] },
      }),
    )
  })

  it.each(LAYOUTS)('offers this Mac’s repositories of one path on two servers, $layout, each cloned from its own', async ({ other }) => {
    const at = twoServers(other, ['/bitbucket', other.base], [])
    await waitFor(() => expect(screen.getAllByRole('button', { name: 'Clone PLAT/tide' })).toHaveLength(2))
    await userEvent.click(screen.getAllByRole('button', { name: 'Clone PLAT/tide' })[0]!)
    await create('Tide')
    await waitFor(() =>
      expect(at.client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_code',
        from: { connectionId: 'conn_dc', path: ['PLAT', 'tide'] },
      }),
    )
  })

  it('offers a workspace that can’t connect a host from this window none to connect, and a clone by its address alone', async () => {
    onHome(
      { listConnections: vi.fn(async () => ({ ...connectionList, connections: [] })) },
      SOCKET_CALLS.filter((one) => one !== 'ConnectToken'),
    )
    expect(way(/^Clone/).textContent).toContain('From its address')
    expect(await screen.findByRole('searchbox', { name: /repository/ })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Connect/ })).toBeNull()
  })

  it('offers the repositories the workspace found, each read by the grant the workspace made, and no folder picker', async () => {
    const at = onHome()
    await userEvent.click(way(/^A folder/))
    const list = await screen.findByRole('list', { name: 'Repositories on this workspace' })
    await userEvent.click(within(list).getByRole('checkbox', { name: /^site/ }))
    await waitFor(() => expect(at.client.readFolder).toHaveBeenCalledWith({ grant: 'grant_site' }))
    expect(screen.queryByRole('button', { name: /Choose a folder/ })).toBeNull()
    expect(at.host.pickFolders).not.toHaveBeenCalled()
    expect(at.host.findRepositories).not.toHaveBeenCalled()
  })

  it('starts a new repository where the workspace keeps code, with nowhere else to choose', async () => {
    const at = onHome()
    await userEvent.click(way(/^Start empty/))
    await named('Tide Tables')
    await userEvent.click(screen.getByRole('button', { name: 'Start it on this workspace' }))
    await waitFor(() => expect(at.client.placeRepository).toHaveBeenCalledWith({ grant: 'grant_code', name: 'Tide Tables' }))
    expect(screen.queryByRole('button', { name: /^Change/ })).toBeNull()
    expect(at.host.pickPlace).not.toHaveBeenCalled()
  })

  it('puts its new repository on GitHub there before the project is made, as this computer’s window does', async () => {
    const at = onHome({
      listConnections: vi.fn(async () => connected),
      listRepositoryOwners: vi.fn(async () => [{ id: 'ada', name: 'ada', kind: 'user' as const }]),
      publishRepository: vi.fn(async () => ({ remote: 'ada/tide-tables', webUrl: 'https://github.com/ada/tide-tables', branch: 'main' })),
    })
    await userEvent.click(way(/^Start empty/))
    await named('Tide Tables')
    await userEvent.click(screen.getByRole('button', { name: 'Start it on this workspace' }))
    const code = await screen.findByRole('radiogroup', { name: 'Where its code lives' })
    expect(within(code).getByRole('radio', { name: /A new repository on GitHub/ })).toBeTruthy()
    await create('Tide Tables')
    await waitFor(() => expect(at.onCreated).toHaveBeenCalled())
    expect(at.client.publishRepository).toHaveBeenCalledWith(
      expect.objectContaining({ connectionId: 'conn1', owner: { id: 'ada', name: 'ada', kind: 'user' }, name: 'tide-tables' }),
    )
  })

  it('makes it with a code host and a tracker connected there, offering neither where the workspace won’t let this window use them', async () => {
    // A workspace of a release before a window on another computer could set a project's tracker, nor publish its code there.
    const later = ['SetProjectTracker', 'ListContainers', 'PublishRepository', 'ListRepositoryOwners']
    const before = SOCKET_CALLS.filter((tag) => !later.includes(tag))
    const at = onHome({ listConnections: vi.fn(async () => connected) }, before)
    await userEvent.click(way(/^Start empty/))
    await named('Tide Tables')
    await userEvent.click(screen.getByRole('button', { name: 'Start it on this workspace' }))
    await waitFor(() => expect(at.client.placeRepository).toHaveBeenCalled())
    expect(screen.queryByRole('radiogroup', { name: 'Where its code lives' })).toBeNull()
    expect(screen.queryByRole('radio', { name: /Linear/ })).toBeNull()
    await create('Tide Tables')
    await waitFor(() => expect(at.onCreated).toHaveBeenCalled())
    expect(at.client.makeRepository).toHaveBeenCalled()
    expect(at.client.openProject).toHaveBeenCalled()
    for (const call of [at.client.publishRepository, at.client.listRepositoryOwners, at.client.setProjectTracker, at.client.listContainers])
      expect(call).not.toHaveBeenCalled()
  })

  it('says where it couldn’t ask the workspace where a new repository goes, and lets Create go on once it can', async () => {
    let failing = true
    const at = onHome({
      findWorkspaceFolders: vi.fn(async () => {
        if (failing) throw new ApiError({ reason: 'Disconnected', message: 'The workspace disconnected.' })
        return workspaceFolders
      }),
    })
    await userEvent.click(way(/^Start empty/))
    await named('Tide Tables')
    await userEvent.click(screen.getByRole('button', { name: 'Start it on this workspace' }))
    expect(await screen.findByText('The workspace disconnected.')).not.toBeNull()
    expect(draftsOf(at.client).get()?.reading).toEqual([])
    failing = false
    await userEvent.click(screen.getByRole('button', { name: 'Start it on this workspace' }))
    await waitFor(() => expect(at.client.placeRepository).toHaveBeenCalled())
    await create('Tide Tables')
    await waitFor(() => expect(at.onCreated).toHaveBeenCalled())
  })

  it('says it couldn’t look on the workspace, rather than that it found nothing there, and looks again', async () => {
    let failing = true
    const at = onHome({
      findWorkspaceFolders: vi.fn(async () => {
        if (failing) throw new ApiError({ reason: 'Disconnected', message: 'The workspace disconnected.' })
        return workspaceFolders
      }),
    })
    await userEvent.click(way(/^A folder/))
    expect(await screen.findByText('Couldn’t look on this workspace just now.')).not.toBeNull()
    failing = false
    await userEvent.click(screen.getByRole('button', { name: 'Look again' }))
    const list = await screen.findByRole('list', { name: 'Repositories on this workspace' })
    expect(within(list).getByRole('checkbox', { name: /^site/ })).not.toBeNull()
    expect(at.client.findWorkspaceFolders).toHaveBeenCalled()
  })

  it('asks before an update that stops tasks running on the workspace, and updates only once the person says so', async () => {
    const { workspaces } = onLinuxWorkspace('runner-1')
    const update = vi.fn(async () => ({ state: 'applied' as const }))
    const busy: Host['workspaces'] = {
      ...workspaces,
      update,
      overview: vi.fn(async () => ({
        workspaces: [],
        windows: {},
        projects: { [`home_${'6'.repeat(32)}`]: { live: true, list: [{ id: 'p1', name: 'Site', ink: 'teal', working: 2, yours: 0 }] } },
        opened: {},
      })),
    }
    onHome({}, null, fakeHost({ workspaces: busy }))
    expect(await screen.findByText('2 tasks are running on runner-1. They stop while it restarts.')).not.toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Update runner-1' }))
    expect(screen.getByText('Stop 2 running tasks?')).not.toBeNull()
    expect(update).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    await userEvent.click(screen.getByRole('button', { name: 'Update runner-1' }))
    await userEvent.click(screen.getByRole('button', { name: 'Update anyway' }))
    expect(update).toHaveBeenCalledOnce()
    await waitFor(() => expect(workspaces.reconnect).toHaveBeenCalledOnce())
  })

  it('asks a workspace from before windows made projects there to update, with its command, and asks it nothing else', async () => {
    const at = onHome({}, null)
    expect(await screen.findByText(/this workspace runs an older Althar. Once it’s updated/)).not.toBeNull()
    // Not read how the workspace was installed: where Althar installs one, folded away, and said so.
    await userEvent.click(screen.getByRole('button', { name: 'How to update it' }))
    await waitFor(() => expect(document.querySelector('code')?.textContent).toBe(`sh ${USUAL_LAUNCHER} update --apply --wait`))
    expect(screen.getByText(/That’s for a workspace Althar installed/)).not.toBeNull()
    expect(screen.getByRole('button', { name: 'Copy the update command' })).not.toBeNull()
    expect(at.client.findWorkspaceFolders).not.toHaveBeenCalled()
  })
})
