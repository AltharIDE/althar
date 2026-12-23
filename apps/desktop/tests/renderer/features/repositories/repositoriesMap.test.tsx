import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type ConnectionList, type HostRepository, type ProjectRepository } from '@althar/contracts'
import { Brand, ChangeTarget, HostReach } from '@althar/ui/foundations'
import { SettingsLayout } from '@althar/ui/setup'

import type { Client } from '../../../../src/renderer/data/client'
import type { Opening } from '../../../../src/renderer/features/connections/ConnectDialog'
import { CodeSection } from '../../../../src/renderer/features/projectSettings/CodeSection'
import { ForkOffer, useForkOffer } from '../../../../src/renderer/features/repositories/ForkOffer'
import { entryOf, hostsOf, Repositories } from '../../../../src/renderer/features/repositories/Repositories'
import { useRepositories } from '../../../../src/renderer/features/repositories/useRepositories'
import { connectionList, fakeClient, fakeHost, githubConnection, project, repositories } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A project's repositories as the map draws them, where the rest of their
 * tests don't go: one not on this Mac, in a folder of a repository, staying
 * here, or on a host Althar doesn't know or must sign in to again; a
 * repository's own page, opened from its card; and one cloned into it.
 */

const [api, web, infra] = repositories as [ProjectRepository, ProjectRepository, ProjectRepository]

/** On a settings page, as the project's settings set it, where the settings system draws its parts. */
function Page({ children }: { children: ReactNode }) {
  return (
    <SettingsLayout section="code" title="Code and issues" side={null}>
      {children}
    </SettingsLayout>
  )
}

/** The section as Code and issues has it, with nothing but its repositories to say. */
function Section({ onConnect = () => {} }: { onConnect?: (opening: Opening) => void }) {
  return (
    <Page>
      <CodeSection projectId="p1" trackers={[]} list={connectionList} onConnect={onConnect} onManage={() => {}} />
    </Page>
  )
}

/** The section, its repositories read as given. */
const section = (got: ReadonlyArray<ProjectRepository>, overrides: Parameters<typeof fakeClient>[0] = {}) => {
  const onConnect = vi.fn()
  const fake = fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })),
    getRepositories: vi.fn(async () => got),
    ...overrides,
  })
  withServices(<Section onConnect={onConnect} />, fake.client)
  return { ...fake, onConnect }
}

/** A repository's own page, opened from its card on the map. */
const openPage = async (name: string) => {
  await userEvent.click(await screen.findByRole('button', { name: new RegExp(`^${name}`) }))
  return within(await screen.findByRole('heading', { name }).then((heading) => heading.closest('div')!.parentElement!))
}

describe('a repository on the map', () => {
  it('says where it is, inside a repository too, and nothing of a place or host it hasn’t', () => {
    expect(entryOf({ ...api, folder: 'packages/sdk' })).toMatchObject({ where: '~/code/kestrel-api/packages/sdk' })
    expect(entryOf({ ...api, path: null, branch: null, host: null })).toEqual({ id: 'repo_api', name: 'kestrel-api' })
  })

  it('names a remote on a host Althar doesn’t know', () => {
    const unknown = {
      ...infra,
      host: { product: null, name: 'git.northwind.io', instance: null, path: 'ops/infra', url: null, account: null },
    }
    expect(entryOf(unknown).remote).toEqual({ host: 'elsewhere:git.northwind.io', path: 'ops/infra' })
    expect(hostsOf([unknown])).toEqual([{ id: 'elsewhere:git.northwind.io', name: 'git.northwind.io', reach: HostReach.Unknown }])
  })

  it('draws each host once, with its server and its sign-in as it stands', () => {
    const own = {
      ...infra,
      host: { ...infra.host!, instance: 'gitlab.northwind.io', account: { login: 'dana', state: 'reauth_required' as const } },
    }
    expect(hostsOf([api, web, own, { ...api, id: 'repo_sdk', host: null }])).toEqual([
      { id: 'github:GitHub', name: 'GitHub', brand: Brand.GitHub, reach: HostReach.Connected, account: 'you' },
      {
        id: 'gitlab:gitlab.northwind.io',
        name: 'GitLab',
        brand: Brand.GitLab,
        instance: 'gitlab.northwind.io',
        reach: HostReach.SignInAgain,
        account: 'dana',
      },
    ])
  })

  it('tells the map where a fork’s pushes and pull requests go, and nothing of pushing upstream where its host hasn’t said', () => {
    const fork = (set: Partial<NonNullable<ProjectRepository['fork']>>) => ({ ...web, fork: { ...web.fork!, ...set } })
    expect(entryOf(fork({ target: 'upstream', canPush: false })).fork).toEqual({
      upstream: 'kestrel/web',
      target: ChangeTarget.Upstream,
      canPush: false,
    })
    expect(entryOf(fork({ target: 'upstream_branch', canPush: true })).fork).toEqual({
      upstream: 'kestrel/web',
      target: ChangeTarget.UpstreamBranch,
      canPush: true,
    })
    expect(entryOf(fork({ canPush: null })).fork).toEqual({ upstream: 'kestrel/web', target: ChangeTarget.Fork })
  })
})

describe('a project’s repositories part', () => {
  function Part({ onConnect, onOpen = () => {} }: { onConnect: (opening: Opening) => void; onOpen?: (id: string) => void }) {
    return (
      <Page>
        <Repositories model={useRepositories('p1')} connections={connectionList} onConnect={onConnect} onOpen={onOpen} />
      </Page>
    )
  }

  it('connects a host its work goes to, over the page, and opens a repository’s page from its card', async () => {
    const onConnect = vi.fn()
    const onOpen = vi.fn()
    const { client } = fakeClient({ getRepositories: vi.fn(async () => [{ ...api, host: null }, infra]) })
    withServices(<Part onConnect={onConnect} onOpen={onOpen} />, client)
    const here = within(await screen.findByRole('list', { name: 'On this Mac' }))
    expect(here.getByText('~/code/kestrel-api')).toBeTruthy()
    expect(screen.getByText('Its work stays on this Mac.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Connect GitLab' }))
    expect(onConnect).toHaveBeenCalledWith({ service: 'gitlab' })
    await userEvent.click(here.getByRole('button', { name: /^kestrel-infra/ }))
    expect(onOpen).toHaveBeenCalledWith('repo_infra')
  })

  it('says where tasks work under its ⓘ, in its worktrees once they are made, never in the person’s own', async () => {
    const { client } = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })) })
    withServices(<Part onConnect={vi.fn()} />, client)
    await userEvent.hover(await screen.findByRole('button', { name: 'About repositories' }))
    expect(await screen.findByText(/Tasks work in their own worktrees, in ~\/Althar\/kestrel, never in yours\./)).toBeTruthy()
  })
})

describe('a repository’s own page', () => {
  it('says where it is and where its work goes, opens it on its host, and goes back to its card', async () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    section(repositories)
    const page = await openPage('kestrel-api')
    expect(page.getByText('~/code/kestrel-api')).toBeTruthy()
    expect(page.getByText('kestrel/api')).toBeTruthy()
    // The section's other parts give way to it.
    expect(screen.queryByRole('region', { name: 'Trackers' })).toBeNull()
    await userEvent.click(page.getByRole('button', { name: 'Open on GitHub' }))
    expect(opened).toHaveBeenCalledWith('https://github.com/kestrel/api', '_blank')
    opened.mockRestore()
    await userEvent.click(page.getByRole('button', { name: 'Code and issues' }))
    expect(await screen.findByRole('region', { name: 'Trackers' })).toBeTruthy()
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: /^kestrel-api/ })))
  })

  it('connects its host, or signs in to it again, over the page, and says who opens its pull requests till then', async () => {
    const signedOut = { ...api, host: { ...api.host!, account: { login: 'you', state: 'reauth_required' as const } } }
    const { onConnect } = section([signedOut, infra])
    let page = await openPage('kestrel-api')
    await userEvent.click(page.getByRole('button', { name: 'Sign in to GitHub again' }))
    expect(onConnect).toHaveBeenCalledWith({ service: 'github' })
    await userEvent.click(page.getByRole('button', { name: 'Code and issues' }))
    page = await openPage('kestrel-infra')
    await userEvent.click(page.getByRole('button', { name: 'Connect GitLab' }))
    expect(onConnect).toHaveBeenLastCalledWith({ service: 'gitlab' })
    await userEvent.hover(page.getByRole('button', { name: 'More about its work goes to' }))
    expect(await screen.findByText('You open its pull requests until Althar is connected there.')).toBeTruthy()
  })

  it('changes the branch its new tasks work toward, saying what that changes, at once', async () => {
    let kept: string | null = null
    const { client } = section([], {
      getRepositories: vi.fn(async () => [{ ...api, defaultBranch: 'main', workToward: kept, branches: ['main', 'release/2.4'] }, web]),
      setRepository: vi.fn(async (change: { workToward?: string | null }) => {
        kept = change.workToward ?? null
      }),
    })
    const page = await openPage('kestrel-api')
    await userEvent.click(page.getByRole('button', { name: 'Work toward in kestrel-api: main' }))
    expect(await screen.findByText(/New tasks start from this branch and open their pull requests into it/)).toBeTruthy()
    await userEvent.click(screen.getByRole('option', { name: /release\/2\.4/ }))
    expect(await page.findByRole('button', { name: 'Work toward in kestrel-api: release/2.4' })).toBeTruthy()
    await waitFor(() =>
      expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'repo_api', workToward: 'release/2.4' }),
    )
  })

  it('says why a branch didn’t hold, where it was picked, and puts it back', async () => {
    section([], {
      getRepositories: vi.fn(async () => [{ ...api, defaultBranch: 'main', workToward: null, branches: ['main', 'gone'] }, web]),
      setRepository: vi.fn(async () => {
        throw new ApiError({ reason: 'BranchNotFound', message: 'kestrel-api has no branch gone, on its remote or here.' })
      }),
    })
    const page = await openPage('kestrel-api')
    await userEvent.click(page.getByRole('button', { name: 'Work toward in kestrel-api: main' }))
    await userEvent.click(await screen.findByRole('option', { name: 'gone' }))
    expect((await page.findByRole('alert')).textContent).toBe('kestrel-api has no branch gone, on its remote or here.')
    expect(await page.findByRole('button', { name: 'Work toward in kestrel-api: main' })).toBeTruthy()
  })

  it('says the branch new tasks work toward for a repository with no remote too, not the one checked out', async () => {
    section([{ ...api, host: null, branch: 'spike', defaultBranch: 'main', workToward: 'next', branches: ['main', 'next', 'spike'] }])
    const page = await openPage('kestrel-api')
    expect(page.getByRole('button', { name: 'Work toward in kestrel-api: next' })).toBeTruthy()
    expect(page.queryByText('spike')).toBeNull()
  })

  it('leaves one out at once, saying what its tasks keep, and never the last', async () => {
    const { client } = section([{ ...api, tasks: 2 }, web])
    let page = await openPage('kestrel-api')
    expect(page.getByText('The 2 tasks using it keep it')).toBeTruthy()
    vi.mocked(client.getRepositories).mockResolvedValue([web])
    await userEvent.click(page.getByRole('button', { name: 'Leave kestrel-api out of the project' }))
    // Back on the map at once, without it.
    expect(screen.queryByRole('button', { name: /^kestrel-api/ })).toBeNull()
    await waitFor(() => expect(client.leaveOutRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'repo_api' }))
    page = await openPage('kestrel-web')
    expect(page.queryByRole('button', { name: /^Leave/ })).toBeNull()
  })

  it('puts one whose work stays here on a host connected, or connects one first, over the page', async () => {
    const { onConnect } = section([{ ...api, host: null }, web], {
      listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection] })),
      listRepositoryOwners: vi.fn(async () => [{ id: 'you', login: 'you', name: 'You', kind: 'user' as const }]),
    })
    // The section is given the connections it opens on: GitHub connected.
    const page = await openPage('kestrel-api')
    expect(page.getByText('Stays on this Mac')).toBeTruthy()
    await userEvent.click(page.getByRole('button', { name: 'Push to…' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Connect GitLab…' }))
    expect(onConnect).toHaveBeenCalledWith({ service: 'gitlab' })
  })

  it('says where a fork’s pull requests open, and changes it at once', async () => {
    const { client } = section(repositories)
    const page = await openPage('kestrel-web')
    expect(page.getByText('kestrel/web')).toBeTruthy()
    await userEvent.click(page.getByRole('combobox', { name: 'Where kestrel-web’s pull requests open' }))
    await userEvent.click(await screen.findByRole('option', { name: 'kestrel/web' }))
    await waitFor(() =>
      expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'repo_web', changeTarget: 'upstream' }),
    )
  })

  it('says plainly where its host says the person can’t push to the repository it forks', async () => {
    section([api, { ...web, fork: { ...web.fork!, target: 'upstream', canPush: false } }])
    const page = await openPage('kestrel-web')
    expect(page.getByText('You can’t push to kestrel/web yet.')).toBeTruthy()
  })
})

describe('a repository cloned into a project that has some', () => {
  const hosted = (path: string): HostRepository => ({
    path: path.split('/'),
    description: null,
    private: true,
    pushedAt: null,
    webUrl: `https://github.com/${path}`,
    archived: false,
  })
  const connected: ConnectionList = { ...connectionList, connections: [githubConnection] }

  function Part() {
    return <Repositories model={useRepositories('p1')} connections={connected} onConnect={vi.fn()} onOpen={vi.fn()} />
  }

  /** The way to start cloning one, at the section's heading, and to put it away: it says whether it is open. */
  const toggle = async () =>
    (await screen.findAllByRole('button', { name: 'Clone' })).find((button) => button.hasAttribute('aria-expanded'))!

  const opened = (overrides: Parameters<typeof fakeClient>[0] = {}, host: Parameters<typeof fakeHost>[0] = {}) => {
    const fake = fakeClient({
      getRepositories: vi.fn(async () => [api, web]),
      listHostRepositories: vi.fn(async () => [hosted('kestrel/api'), hosted('kestrel/mobile')]),
      cloneRepository: vi.fn(async () => ({ grant: 'grant_mobile', path: '/Users/me/code/mobile' })),
      ...overrides,
    })
    const fakes = fakeHost(host)
    withServices(<Part />, fake.client, fakes)
    return { ...fake, host: fakes }
  }

  it('offers your repositories it hasn’t, clones the one chosen where you keep code, and adds it, shown on the map at once', async () => {
    let cloned: (value: { grant: string; path: string }) => void = () => undefined
    const { client, host } = opened({
      cloneRepository: vi.fn(() => new Promise<{ grant: string; path: string }>((resolve) => (cloned = resolve))),
    })
    await userEvent.click(await toggle())
    const panel = within(await screen.findByRole('region', { name: 'Clone a repository' }))
    const rows = await panel.findAllByRole('button', { name: /^Clone [a-z]/ })
    // kestrel/api is the project's already.
    expect(rows.map((row) => row.getAttribute('aria-label'))).toEqual(['Clone kestrel/mobile'])
    await userEvent.click(rows[0]!)
    // Where it lands, on the row chosen.
    expect(await panel.findByText('~/code/mobile')).toBeTruthy()
    await userEvent.click(panel.getByRole('button', { name: 'Clone' }))
    // Put away at once, folding away, the clone waiting where it goes.
    expect((await toggle()).getAttribute('aria-expanded')).toBe('false')
    expect(await within(screen.getByRole('list', { name: /^On / })).findByText('~/code/mobile')).toBeTruthy()
    expect(host.clonePlace).toHaveBeenCalled()
    await waitFor(() =>
      expect(client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_code',
        from: {
          connectionId: githubConnection.id,
          path: ['kestrel', 'mobile'],
        },
      }),
    )
    cloned({ grant: 'grant_mobile', path: '/Users/me/code/mobile' })
    await waitFor(() => expect(client.addRepositories).toHaveBeenCalledWith({ projectId: 'p1', grant: 'grant_mobile' }))
    expect(client.prepareFolder).toHaveBeenCalledWith({ grant: 'grant_mobile', path: '/Users/me/code/mobile' })
  })

  it('stops a sign-in started in the panel the moment it is put away: one answered after is cancelled, and opens nothing', async () => {
    type Started = Awaited<ReturnType<Client['startSignIn']>>
    let started: (value: Started) => void = () => undefined
    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    // GitHub signed in to in the browser, through its app.
    const browsing: ConnectionList = {
      ...connectionList,
      products: connectionList.products.map((one) => (one.product === 'github' ? { ...one, browserSignIn: true } : one)),
    }
    const { client } = fakeClient({
      listConnections: vi.fn(async () => browsing),
      getRepositories: vi.fn(async () => [api, web]),
      getConnectGuide: vi.fn(async () => ({ service: 'github' as const, places: [], clis: [], email: null, tokenPages: [] })),
      startSignIn: vi.fn(() => new Promise<Started>((resolve) => (started = resolve))),
    })
    function Unconnected() {
      return <Repositories model={useRepositories('p1')} connections={browsing} onConnect={vi.fn()} onOpen={vi.fn()} />
    }
    withServices(<Unconnected />, client)
    const button = await toggle()
    await userEvent.click(button)
    const panel = within(await screen.findByRole('region', { name: 'Clone a repository' }))
    await userEvent.click(await panel.findByRole('button', { name: 'Connect GitHub' }))
    await userEvent.click(await panel.findByRole('button', { name: /^Continue with GitHub/ }))
    await waitFor(() => expect(client.startSignIn).toHaveBeenCalled())
    // Put away while GitHub is still being asked; then GitHub answers.
    await userEvent.click(button)
    started({ flowId: 'flow_late', kind: 'browser', url: 'https://github.com/login/oauth/authorize' })
    await waitFor(() => expect(client.cancelSignIn).toHaveBeenCalledWith({ flowId: 'flow_late' }))
    expect(open).not.toHaveBeenCalled()
    // Opened again, it starts afresh: no walk left from before.
    await userEvent.click(button)
    expect(
      await within(await screen.findByRole('region', { name: 'Clone a repository' })).findByRole('button', { name: 'Connect GitHub' }),
    ).toBeTruthy()
    open.mockRestore()
  })

  it('clones one a URL names, into a folder the person chooses', async () => {
    const { client, host } = opened()
    await userEvent.click(await toggle())
    await userEvent.type(screen.getByRole('searchbox'), 'https://gitlab.com/someone/elsewhere.git')
    await userEvent.click(await screen.findByRole('button', { name: 'Clone someone/elsewhere' }))
    expect(await screen.findByText('~/code/elsewhere')).toBeTruthy()
    // Another folder, from beside Clone: the row says it lands there now.
    await userEvent.click(screen.getByRole('button', { name: 'Choose where it goes' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Another folder…' }))
    expect(await screen.findByText('~/elsewhere/elsewhere')).toBeTruthy()
    expect(host.pickClonePlace).toHaveBeenCalled()
    await userEvent.click(within(screen.getByRole('region', { name: 'Clone a repository' })).getByRole('button', { name: 'Clone' }))
    await waitFor(() =>
      expect(client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_elsewhere',
        from: { url: 'https://gitlab.com/someone/elsewhere.git' },
      }),
    )
    await waitFor(() => expect(client.addRepositories).toHaveBeenCalledWith({ projectId: 'p1', grant: 'grant_mobile' }))
  })

  it('says why a clone didn’t happen, and adds nothing', async () => {
    const { client } = opened({
      cloneRepository: vi.fn(async () => {
        throw new ApiError({ reason: 'GitFailed', message: 'There’s a folder called mobile in ~/code already.' })
      }),
    })
    await userEvent.click(await toggle())
    await userEvent.click(await screen.findByRole('button', { name: 'Clone kestrel/mobile' }))
    await userEvent.click(within(screen.getByRole('region', { name: 'Clone a repository' })).getByRole('button', { name: 'Clone' }))
    expect((await screen.findByRole('alert')).textContent).toBe('There’s a folder called mobile in ~/code already.')
    expect(client.addRepositories).not.toHaveBeenCalled()
  })

  it('offers the same path on another host, which is another repository', async () => {
    // The project's kestrel/api is on GitLab; GitHub's kestrel/api is another one.
    const onGitLab = {
      ...api,
      host: { ...api.host!, product: 'gitlab' as const, name: 'GitLab', url: 'https://gitlab.com/kestrel/api', account: null },
    }
    opened({ getRepositories: vi.fn(async () => [onGitLab, web]) })
    await userEvent.click(await toggle())
    const panel = within(await screen.findByRole('region', { name: 'Clone a repository' }))
    expect(await panel.findByRole('button', { name: 'Clone kestrel/api' })).toBeTruthy()
    expect(panel.getByRole('button', { name: 'Clone kestrel/mobile' })).toBeTruthy()
  })

  /** A checkout named mobile on this computer, its remote `remote`. */
  const withCheckout = (remote: string) =>
    [
      {
        readFolder: vi.fn(async () => ({
          kind: 'repository' as const,
          name: 'mobile',
          repositories: [{ path: '/Users/me/code/mobile', folder: null, name: 'mobile', branch: 'main', remote, commits: true }],
          project: null,
        })),
      },
      {
        findRepositories: vi.fn(async () => ({
          lookedIn: ['~/code'],
          repositories: [{ id: 'found_mobile', name: 'mobile', where: '~/code/mobile', branch: 'main', worked: 0 }],
        })),
      },
    ] as const

  it('clones one of the same name as a checkout here that is another repository, saying where it goes', async () => {
    const [client, host] = withCheckout('git@github.com:someone-else/mobile.git')
    const opening = opened(client, host)
    await userEvent.click(await toggle())
    const panel = within(await screen.findByRole('region', { name: 'Clone a repository' }))
    await waitFor(() => expect(opening.client.readFolder).toHaveBeenCalledWith({ grant: 'grant_found_mobile' }))
    await userEvent.click(await panel.findByRole('button', { name: 'Clone kestrel/mobile' }))
    expect(panel.getByText('~/code/mobile')).toBeTruthy()
    await userEvent.click(panel.getByRole('button', { name: 'Clone' }))
    await waitFor(() =>
      expect(opening.client.cloneRepository).toHaveBeenCalledWith({
        grant: 'grant_code',
        from: {
          connectionId: githubConnection.id,
          path: ['kestrel', 'mobile'],
        },
      }),
    )
  })

  it('adds the checkout here that is the repository, chosen from the list or by its URL pasted, and clones nothing', async () => {
    const [client, host] = withCheckout('git@github.com:kestrel/mobile.git')
    const opening = opened(client, host)
    await userEvent.click(await toggle())
    const panel = within(await screen.findByRole('region', { name: 'Clone a repository' }))
    await userEvent.click(await panel.findByRole('button', { name: 'Add kestrel/mobile' }))
    expect(panel.getByText('At ~/code/mobile')).toBeTruthy()
    expect(panel.queryByRole('button', { name: 'Choose where it goes' })).toBeNull()
    await userEvent.type(panel.getByRole('searchbox'), 'https://github.com/kestrel/mobile')
    await userEvent.click(await panel.findByRole('button', { name: /kestrel\/mobile$/ }))
    await userEvent.click(panel.getByRole('button', { name: 'Add' }))
    await waitFor(() => expect(opening.client.addRepositories).toHaveBeenCalledWith({ projectId: 'p1', grant: 'grant_found_mobile' }))
    expect(opening.client.cloneRepository).not.toHaveBeenCalled()
  })

  it('adds the checkout here a pasted URL names that the host’s list hasn’t, showing Add where it is', async () => {
    const [client, host] = withCheckout('git@github.com:someone/mobile.git')
    const opening = opened(client, host)
    await userEvent.click(await toggle())
    const panel = within(await screen.findByRole('region', { name: 'Clone a repository' }))
    await userEvent.type(panel.getByRole('searchbox'), 'https://github.com/someone/mobile')
    await userEvent.click(await panel.findByRole('button', { name: 'Add someone/mobile' }))
    expect(panel.getByText('At ~/code/mobile')).toBeTruthy()
    expect(panel.queryByRole('button', { name: 'Choose where it goes' })).toBeNull()
    await userEvent.click(panel.getByRole('button', { name: 'Add' }))
    await waitFor(() => expect(opening.client.addRepositories).toHaveBeenCalledWith({ projectId: 'p1', grant: 'grant_found_mobile' }))
    expect(opening.client.cloneRepository).not.toHaveBeenCalled()
  })

  it('asks where it goes where there’s nowhere usual, and clones nothing if the person cancels', async () => {
    const { client, host } = opened({}, { clonePlace: vi.fn(async () => null), pickClonePlace: vi.fn(async () => null) })
    await userEvent.click(await toggle())
    await userEvent.click(await screen.findByRole('button', { name: 'Clone kestrel/mobile' }))
    expect(screen.getByRole('button', { name: 'Choose where it goes' })).toBeTruthy()
    await userEvent.click(within(screen.getByRole('region', { name: 'Clone a repository' })).getByRole('button', { name: 'Clone' }))
    await waitFor(() => expect(host.pickClonePlace).toHaveBeenCalled())
    expect(screen.getByRole('region', { name: 'Clone a repository' })).toBeTruthy()
    expect(client.cloneRepository).not.toHaveBeenCalled()
  })
})

describe('a fork’s branches going upstream', () => {
  const fork = (set: Partial<NonNullable<ProjectRepository['fork']>>): ProjectRepository => ({
    ...web,
    fork: {
      fork: 'you/kestrel-web',
      upstream: 'kestrel/web',
      remote: 'upstream',
      by: 'names',
      target: 'upstream',
      canPush: true,
      offer: true,
      ...set,
    },
  })

  function Offer() {
    return <ForkOffer offer={useForkOffer('p1', useRepositories('p1').repositories)} />
  }

  it('offers to add the repository it was forked from as a remote where its host says it is one, and adds it', async () => {
    const { client } = section([api, fork({ remote: null, by: 'host', offer: false })])
    const page = await openPage('kestrel-web')
    expect(page.getByText('Your clone has no remote for it')).toBeTruthy()
    vi.mocked(client.getRepositories).mockResolvedValue([api, fork({ remote: 'upstream', by: 'host', offer: false })])
    await userEvent.click(page.getByRole('button', { name: 'Add remote' }))
    expect(client.addParentRemote).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: web.id })
    await waitFor(() => expect(page.queryByRole('button', { name: 'Add remote' })).toBeNull())
  })

  it('names the remote its clone has the repository it forks as', async () => {
    section([api, fork({ remote: 'base', by: 'host', offer: false })])
    const page = await openPage('kestrel-web')
    expect(page.getByText(/Your clone calls it base/)).toBeTruthy()
  })

  it('offers it in the settings too, above the repositories, and takes the answer there', async () => {
    const { client } = section([api, fork({})])
    expect(await screen.findByText('You can push to kestrel/web now. Push new tasks’ branches there instead of your fork?')).toBeTruthy()
    vi.mocked(client.getRepositories).mockResolvedValue([api, fork({ target: 'upstream_branch', offer: false })])
    await userEvent.click(screen.getByRole('button', { name: 'Push there' }))
    expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: web.id, changeTarget: 'upstream_branch' })
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Push there' })).toBeNull())
  })

  it('offers it once: accepting sets the project and takes the offer away, with no remote touched', async () => {
    const { client } = fakeClient({ getRepositories: vi.fn(async () => [fork({})]) })
    withServices(<Offer />, client)
    expect(await screen.findByText('You can push to kestrel/web now. Push new tasks’ branches there instead of your fork?')).toBeTruthy()
    vi.mocked(client.getRepositories).mockResolvedValue([fork({ target: 'upstream_branch', offer: false })])
    await userEvent.click(screen.getByRole('button', { name: 'Push there' }))
    expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: web.id, changeTarget: 'upstream_branch' })
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Push there' })).toBeNull())
  })

  it('takes not now for an answer, changing nothing but the offer', async () => {
    const { client } = fakeClient({ getRepositories: vi.fn(async () => [fork({})]) })
    withServices(<Offer />, client)
    await screen.findByRole('button', { name: 'Not now' })
    vi.mocked(client.getRepositories).mockResolvedValue([fork({ offer: false })])
    await userEvent.click(screen.getByRole('button', { name: 'Not now' }))
    expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: web.id, notNow: true })
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Not now' })).toBeNull())
  })

  it('says why, where it was answered, if the host has taken the access away since', async () => {
    const { client } = fakeClient({
      getRepositories: vi.fn(async () => [fork({})]),
      setRepository: vi.fn(async () => {
        throw new ApiError({ reason: 'ProjectRefused', message: 'You can’t push to the repository it was forked from yet.' })
      }),
    })
    withServices(<Offer />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Push there' }))
    expect((await screen.findByRole('alert')).textContent).toBe('You can’t push to the repository it was forked from yet.')
  })

  it('offers nothing without access or once answered', async () => {
    const { client } = fakeClient({ getRepositories: vi.fn(async () => [fork({ offer: false, canPush: false })]) })
    withServices(<Offer />, client)
    await waitFor(() => expect(client.getRepositories).toHaveBeenCalled())
    expect(screen.queryByRole('button', { name: 'Push there' })).toBeNull()
  })
})
