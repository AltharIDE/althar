import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type AgentTools, type SetupPart, type ToolRow } from '@althar/contracts'

import type { Section } from '../../../../../src/renderer/features/settings/setting/sections'
import { addedTo, missingOn } from '../../../../../src/renderer/features/settings/agents/FromThisComputer'
import type { WorkspacesHost } from '../../../../../src/workspaces/workspaces'
import { SettingsPage } from '../../../../../src/renderer/features/settings/SettingsPage'
import { useStart } from '../../../../../src/renderer/features/start/useStart'
import { agentTools, fakeClient, fakeHost, installedSkill, onLinuxWorkspace, remoteConnection, skillCard } from '../../../../fixtures'
import { ServicesProvider } from '../../../../../src/renderer/data/Services'
import { servicesFor, withServices } from '../../../../render'

/*
 * Settings › MCP servers and Settings › Skills: the person's own as modules, opening in place of the page; with none, one
 * line, and where they will come from under its ⓘ; those often added, each a press from the form; adding and removing in
 * the person's agents' own files; the switch that keeps their agents outside Althar the same; and what is read saying
 * while it is under way and in words where it failed.
 */

function Settings({ at }: { at: Section }) {
  const [section, setSection] = useState<Section>(at)
  return <SettingsPage start={useStart({ recheck: true })} section={section} onSection={setSection} />
}

const row = (name: string, over: Partial<ToolRow> = {}): ToolRow => ({
  name,
  about: 'npx -y @scope/server',
  sources: [{ from: 'claude', where: '~/.claude.json' }],
  roles: ['lead', 'reviewer', 'coordinator'],
  here: { claude: 'in', codex: 'missing', opencode: 'missing' },
  offIn: [],
  repository: null,
  way: 'command',
  signIn: { claude: 'none', codex: 'unknown', opencode: 'unknown' },
  failed: null,
  home: null,
  from: null,
  ...over,
})

const tools = (over: Partial<AgentTools> = {}): AgentTools => ({ ...agentTools, ...over })

const main = () => within(screen.getByRole('main'))

describe('Settings › MCP servers', () => {
  it('says, with none, what will be here and where they come from, offers the ones often added, and keeps the sync switch below', async () => {
    withServices(<Settings at="mcp-servers" />, fakeClient({ getAgentTools: vi.fn(async () => tools()) }).client)
    expect(await main().findByText('No MCP servers yet')).toBeTruthy()
    // Each agent's own file, which Althar reads, under the line's ⓘ.
    await userEvent.hover(main().getByRole('button', { name: 'Where your agents keep their servers' }))
    for (const file of ['~/.claude.json', '~/.codex/config.toml', '~/.config/opencode/opencode.json'])
      expect(await screen.findByText(file)).toBeTruthy()
    const often = within(main().getByRole('region', { name: 'Often added' }))
    for (const name of ['github', 'linear', 'figma', 'notion', 'playwright'])
      expect(often.getByRole('button', { name: `Add ${name}` })).toBeTruthy()
    expect(often.getByRole('button', { name: 'Another server' })).toBeTruthy()
    expect(main().getByRole('switch', { name: 'Same servers everywhere' })).toBeTruthy()
    // Nothing changed yet: what sync changed isn't there to show.
    expect(main().queryByRole('button', { name: /what it changed/i })).toBeNull()
  })

  it('offers only the servers often added that the person hasn’t, and adds another from their section once none are left', async () => {
    const often = ['github', 'linear', 'figma', 'notion', 'playwright']
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ servers: [row('github')] })) })
    const { unmount } = withServices(<Settings at="mcp-servers" />, client)
    const offered = within(await main().findByRole('region', { name: 'Often added' }))
    expect(offered.queryByRole('button', { name: 'Add github' })).toBeNull()
    expect(offered.getByRole('button', { name: 'Add linear' })).toBeTruthy()
    unmount()
    const every = fakeClient({ getAgentTools: vi.fn(async () => tools({ servers: often.map((name) => row(name)) })) })
    withServices(<Settings at="mcp-servers" />, every.client)
    await main().findByRole('button', { name: /^playwright/ })
    expect(main().queryByRole('region', { name: 'Often added' })).toBeNull()
    await userEvent.click(within(main().getByRole('region', { name: 'Your servers' })).getByRole('button', { name: 'Add a server' }))
    expect(await screen.findByRole('dialog', { name: 'Add an MCP server' })).toBeTruthy()
  })

  it('puts what failed first, then what waits on the person, then the rest, a round switch each', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () =>
        tools({
          servers: [
            row('context7'),
            row('linear', {
              signIn: { claude: 'yes', codex: 'no', opencode: 'unknown' },
              here: { claude: 'in', codex: 'added', opencode: 'missing' },
            }),
            row('notion', { failed: { agent: 'claude', why: 'Notion refused its sign-in', at: '2026-11-08T10:00:00.000Z' } }),
          ],
        }),
      ),
    })
    withServices(<Settings at="mcp-servers" />, client)
    await main().findByRole('button', { name: /^notion/ })
    const names = main()
      .getAllByRole('button', { name: /^(context7|linear|notion)/ })
      .map((one) => /(context7|linear|notion)/.exec(one.textContent ?? '')?.[1])
    expect(names).toEqual(['notion', 'linear', 'context7'])
    expect(main().getByText('Failed to start')).toBeTruthy()
    expect(main().getByText('Codex isn’t signed in')).toBeTruthy()
    // The round switch gives it to every role or none.
    await userEvent.click(main().getByRole('switch', { name: 'context7' }))
    expect(client.setToolRoles).toHaveBeenCalledWith({ kind: 'server', name: 'context7', roles: [], projectId: null, repository: null })
  })

  it('opens a server in place, with each agent’s own file and its tools counted, and back returns to its tile', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools({ servers: [row('linear', { about: 'https://mcp.linear.app/mcp', way: 'address' })] })),
      getServerDetail: vi.fn(async ({ name }: { name: string }) => ({
        name,
        runs: 'https://mcp.linear.app/mcp',
        files: [
          {
            agent: 'claude' as const,
            where: '~/.claude.json',
            state: 'yours' as const,
            lines: ['"linear": {', '  "type": "http"', '}'],
            runs: 'https://mcp.linear.app/mcp',
            why: null,
            signIn: 'yes' as const,
          },
        ],
        tools: 23,
        toolsWhy: null,
      })),
    })
    withServices(<Settings at="mcp-servers" />, client)
    // Which of the person's agents have it, at its end.
    expect((await main().findByRole('button', { name: /^linear/ })).textContent).toContain('Claude Code')
    await userEvent.click(main().getByRole('button', { name: /^linear/ }))
    expect(await main().findByText('23 tools')).toBeTruthy()
    expect(client.getServerDetail).toHaveBeenCalledWith({ name: 'linear', repository: null })
    expect(main().getByText('~/.claude.json')).toBeTruthy()
    // The way back is named for the page it goes back to.
    await userEvent.click(main().getByRole('button', { name: 'MCP servers' }))
    await waitFor(() => expect(document.activeElement).toBe(main().getByRole('button', { name: /^linear/ })))
  })

  it('turns on a repository’s own server as the file its sheet shows sets it up, where its row was read again since', async () => {
    const own = (setUp: string) => row('docs', { repository: 'p_kestrel', roles: [], about: 'docs-mcp', setUp })
    const getAgentTools = vi.fn(async () => tools({ servers: [own('first')] }))
    const { client } = fakeClient({
      getAgentTools,
      getServerDetail: vi.fn(async ({ name }: { name: string }) => ({
        name,
        runs: 'docs-mcp',
        setUp: 'first',
        files: [
          {
            agent: 'repository' as const,
            where: '.mcp.json',
            state: 'yours' as const,
            lines: ['"env": { "DOCS_TOKEN": "${DOCS_TOKEN}" }'],
            runs: 'docs-mcp',
            why: null,
            signIn: 'unknown' as const,
          },
        ],
        tools: null,
        toolsWhy: null,
      })),
    })
    const services = servicesFor(client)
    render(
      <ServicesProvider value={services}>
        <Settings at="mcp-servers" />
      </ServicesProvider>,
    )
    await userEvent.click(await main().findByRole('button', { name: /^docs/ }))
    expect(await main().findByText(/DOCS_TOKEN/)).toBeTruthy()
    // Its variable changed and the command didn't: its row reads the same, and its sheet still shows the file as it was.
    getAgentTools.mockImplementation(async () => tools({ servers: [own('second')] }))
    await services.cache.invalidateQueries({ queryKey: ['agentTools', null] })
    await userEvent.click(main().getByRole('switch', { name: /lead/i }))
    expect(client.setToolRoles).toHaveBeenCalledWith(expect.objectContaining({ name: 'docs', repository: 'p_kestrel', setUp: 'first' }))
  })

  it('shows a repository’s own server as its file was read, with no role of the set-up its row still has, and turns on only the role pressed', async () => {
    const own = (setUp: string, about: string, roles: ToolRow['roles']) => row('docs', { repository: 'p_kestrel', roles, about, setUp })
    const getAgentTools = vi.fn(async () => tools({ servers: [own('first', 'docs-mcp', ['lead'])] }))
    const { client } = fakeClient({
      getAgentTools,
      getServerDetail: vi.fn(async ({ name }: { name: string }) => ({
        name,
        runs: 'docs-other',
        setUp: 'second',
        files: [
          {
            agent: 'repository' as const,
            where: '.mcp.json',
            state: 'yours' as const,
            lines: ['"command": "docs-other"'],
            runs: 'docs-other',
            why: null,
            signIn: 'unknown' as const,
          },
        ],
        tools: null,
        toolsWhy: null,
      })),
    })
    withServices(<Settings at="mcp-servers" />, client)
    await userEvent.click(await main().findByRole('button', { name: /^docs/ }))
    expect(await main().findByText('docs-other')).toBeTruthy()
    expect(main().queryByText('docs-mcp')).toBeNull()
    expect(main().getByRole('switch', { name: /lead/i }).getAttribute('aria-checked')).toBe('false')
    // The two were of different set-ups, so they are read again.
    await waitFor(() => expect(getAgentTools.mock.calls.length).toBeGreaterThan(1))
    await userEvent.click(main().getByRole('switch', { name: /review/i }))
    expect(client.setToolRoles).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ name: 'docs', repository: 'p_kestrel', roles: ['reviewer'], setUp: 'second' }),
    )
  })

  it('offers a server’s sign-in on this computer, and none on another computer’s workspace, where it would open a browser there', async () => {
    const signedOut = (connection: ReturnType<typeof remoteConnection> | undefined) =>
      fakeClient({
        ...(connection === undefined ? {} : { connection }),
        getAgentTools: vi.fn(async () => tools({ servers: [row('linear', { about: 'https://mcp.linear.app/mcp', way: 'address' })] })),
        getServerDetail: vi.fn(async ({ name }: { name: string }) => ({
          name,
          runs: 'https://mcp.linear.app/mcp',
          files: [
            {
              agent: 'claude' as const,
              where: '~/.claude.json',
              state: 'yours' as const,
              lines: ['"linear": {', '}'],
              runs: 'https://mcp.linear.app/mcp',
              why: null,
              signIn: 'no' as const,
            },
          ],
          tools: null,
          toolsWhy: null,
        })),
      })
    const here = signedOut(undefined)
    const { unmount } = withServices(<Settings at="mcp-servers" />, here.client)
    await userEvent.click(await main().findByRole('button', { name: /^linear/ }))
    await userEvent.click(await main().findByRole('button', { name: /^Sign in/ }))
    expect(here.client.signInToolServer).toHaveBeenCalledWith({ agent: 'claude', name: 'linear' })
    unmount()
    const away = signedOut(remoteConnection())
    withServices(<Settings at="mcp-servers" />, away.client)
    await userEvent.click(await main().findByRole('button', { name: /^linear/ }))
    expect(await main().findByText('~/.claude.json')).toBeTruthy()
    expect(main().queryByRole('button', { name: /^Sign in/ })).toBeNull()
  })

  it('on a workspace, names this computer’s servers its agents don’t have, and has main add them there once the person says so', async () => {
    const studio = onLinuxWorkspace()
    let there = [row('linear', { about: 'https://mcp.linear.app/mcp', way: 'address' })]
    const { client } = fakeClient({ connection: studio.connection, getAgentTools: vi.fn(async () => tools({ servers: there })) })
    // What main says of this computer's servers: names and the variables they read, never what their settings write out.
    const servers = [
      { name: 'linear', reads: [] },
      { name: 'github', reads: ['GITHUB_TOKEN'] },
      { name: 'sentry', reads: [] },
    ]
    // Main asks the person, then adds: the first time they say no; the second, the workspace takes them while the test looks.
    let taken = () => {}
    const held = new Promise<void>((resolve) => (taken = resolve))
    const addThisComputerServers = vi
      .fn<NonNullable<WorkspacesHost['addThisComputerServers']>>()
      .mockResolvedValueOnce({ cancelled: true, failed: [] })
      .mockImplementationOnce(async (names) => {
        await held
        there = [...there, ...names.map((name) => row(name))]
        return { failed: [] }
      })
    const workspaces = { ...studio.workspaces, thisComputerServers: vi.fn(async () => servers), addThisComputerServers }
    withServices(<Settings at="mcp-servers" />, client, { ...fakeHost(), workspaces })
    // Those the workspace has aren't named; those it hasn't are, with the variable the workspace needs set too.
    const line = await main().findByRole('note', { name: '2 MCP servers on this Mac aren’t on studio' })
    expect(
      within(line)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['github', 'sentry'])
    expect(line.textContent).toContain('github reads GITHUB_TOKEN: set it on studio too.')
    await userEvent.click(within(line).getByRole('button', { name: 'Add to studio' }))
    // Said no: offered again, nothing said wrong.
    expect(await within(main().getByRole('note')).findByRole('button', { name: 'Add to studio' })).toBeTruthy()
    await userEvent.click(within(main().getByRole('note')).getByRole('button', { name: 'Add to studio' }))
    // Said at once, while main adds them into the agents signed in on the workspace, by name alone.
    expect(main().getByRole('note').textContent).toContain('Adding to studio…')
    expect(
      within(main().getByRole('note'))
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['github', 'sentry'])
    expect(within(main().getByRole('note')).queryByRole('button')).toBeNull()
    expect(addThisComputerServers).toHaveBeenLastCalledWith(['github', 'sentry'], ['claude'])
    expect(client.addServer).not.toHaveBeenCalled()
    taken()
    // Added, the home's list has them and the line goes, not offering them again meanwhile.
    await waitFor(() => expect(main().queryByRole('note')).toBeNull())
    expect(await main().findByRole('button', { name: /^sentry/ })).toBeTruthy()
  })

  it('says in words what the workspace didn’t take, and offers it again', async () => {
    const studio = onLinuxWorkspace()
    const { client } = fakeClient({ connection: studio.connection, getAgentTools: vi.fn(async () => tools({ servers: [] })) })
    const addThisComputerServers = vi.fn(async () => ({
      failed: ['Claude Code wasn’t changed: its `claude` command isn’t on this computer.'],
    }))
    const workspaces = {
      ...studio.workspaces,
      thisComputerServers: vi.fn(async () => [{ name: 'github', reads: [] }]),
      addThisComputerServers,
    }
    withServices(<Settings at="mcp-servers" />, client, { ...fakeHost(), workspaces })
    await userEvent.click(within(await main().findByRole('note')).getByRole('button', { name: 'Add to studio' }))
    expect(await within(main().getByRole('note')).findByText(/its `claude` command isn’t on this computer/)).toBeTruthy()
    expect(within(main().getByRole('note')).getByRole('button', { name: 'Add to studio' })).toBeTruthy()
  })

  it('adds a server to the home’s agents signed in there, else to OpenCode’s settings, which need no program to write', () => {
    expect(
      addedTo([
        { id: 'claude', signedIn: true },
        { id: 'codex', signedIn: false },
        { id: 'opencode', signedIn: true },
      ]),
    ).toEqual(['claude', 'opencode'])
    expect(addedTo([{ id: 'claude', signedIn: false }])).toEqual(['opencode'])
    expect(missingOn([{ name: 'a' }, { name: 'b' }], [{ name: 'b' }])).toEqual([{ name: 'a' }])
  })

  it('names none of this computer’s servers in its own window', async () => {
    const thisComputerServers = vi.fn(async () => [{ name: 'github', reads: [] }])
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ servers: [row('linear')] })) })
    withServices(<Settings at="mcp-servers" />, client, {
      ...fakeHost(),
      workspaces: { ...onLinuxWorkspace().workspaces, thisComputerServers },
    })
    await main().findByRole('button', { name: /^linear/ })
    expect(main().queryByRole('note')).toBeNull()
    expect(thisComputerServers).not.toHaveBeenCalled()
  })

  it('says in words where an opened server’s files couldn’t be read, and reads them again on request', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools({ servers: [row('linear')] })),
      getServerDetail: vi
        .fn()
        .mockRejectedValueOnce(new ApiError({ reason: 'ServerRefused', message: 'The file is unreadable.' }))
        .mockResolvedValue({
          name: 'linear',
          runs: 'x',
          files: [],
          tools: null,
          toolsWhy: 'It needs a sign-in first.',
        }),
    })
    withServices(<Settings at="mcp-servers" />, client)
    await userEvent.click(await main().findByRole('button', { name: /^linear/ }))
    expect(await main().findByText(/The file is unreadable/)).toBeTruthy()
    await userEvent.click(main().getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(vi.mocked(client.getServerDetail).mock.calls.length).toBe(2))
  })

  it('removes a server from every agent once the person confirms, naming where it comes out of', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () =>
        tools({ servers: [row('linear', { here: { claude: 'in', codex: 'added', opencode: 'missing' } })] }),
      ),
      getServerDetail: vi.fn(async ({ name }: { name: string }) => ({
        name,
        runs: 'x',
        files: [
          {
            agent: 'claude' as const,
            where: '~/.claude.json',
            state: 'yours' as const,
            lines: [],
            runs: 'x',
            why: null,
            signIn: 'none' as const,
          },
          {
            agent: 'codex' as const,
            where: '~/.codex/config.toml',
            state: 'copied' as const,
            lines: [],
            runs: 'x',
            why: null,
            signIn: 'none' as const,
          },
          {
            agent: 'opencode' as const,
            where: '~/.config/opencode/opencode.json',
            state: 'missing' as const,
            lines: [],
            runs: 'x',
            why: null,
            signIn: 'unknown' as const,
          },
        ],
        tools: null,
        toolsWhy: null,
      })),
    })
    withServices(<Settings at="mcp-servers" />, client)
    await userEvent.click(await main().findByRole('button', { name: /^linear/ }))
    await screen.findByText('~/.codex/config.toml')
    await userEvent.click(await main().findByRole('button', { name: 'Remove…' }))
    const asked = await screen.findByRole('dialog', { name: 'Remove linear?' })
    const dialog = within(asked)
    const words = asked.textContent
    expect(words).toContain('Claude Code')
    expect(words).toContain('Codex')
    expect(words).not.toContain('OpenCode')
    expect(client.removeServer).not.toHaveBeenCalled()
    await userEvent.click(dialog.getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(client.removeServer).toHaveBeenCalledWith({ name: 'linear' }))
  })

  it('removes a server from its module, asking first, and offers none for a repository’s own', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () =>
        tools({
          servers: [
            row('linear', { here: { claude: 'in', codex: 'added', opencode: 'missing' } }),
            row('postgres', { repository: 'p_kestrel' }),
          ],
        }),
      ),
      removeServer: vi.fn().mockRejectedValueOnce(new Error('Its file is locked.')).mockResolvedValue(undefined),
    })
    withServices(<Settings at="mcp-servers" />, client)
    await main().findByRole('button', { name: /^postgres/ })
    expect(main().queryByRole('button', { name: 'Remove postgres…' })).toBeNull()
    await userEvent.click(main().getByRole('button', { name: 'Remove linear…' }))
    const asked = await screen.findByRole('dialog', { name: 'Remove linear?' })
    expect(asked.textContent).toContain('It comes out of Claude Code and Codex.')
    // What couldn't be done is said in the question, which stays to try again.
    await userEvent.click(within(asked).getByRole('button', { name: 'Remove' }))
    expect(await within(asked).findByText('Its file is locked.')).toBeTruthy()
    await userEvent.click(within(asked).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(client.removeServer).toHaveBeenLastCalledWith({ name: 'linear' })
  })

  it('says what Same servers everywhere writes before it turns on, turns at once, and asks on the way off whether what it added stays', async () => {
    const off = {
      ...agentTools.serverSync,
      targets: [{ agent: 'codex' as const, where: '~/.codex/config.toml', adds: ['linear'], out: [] }],
    }
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools({ servers: [row('linear')], serverSync: off })),
      // Held: the switch shows the press before the runtime answers.
      setToolSync: vi.fn(() => new Promise<void>(() => {})),
    })
    const { unmount } = withServices(<Settings at="mcp-servers" />, client)
    await userEvent.click(await main().findByRole('switch', { name: 'Same servers everywhere' }))
    const asked = within(await screen.findByRole('dialog', { name: 'Give your agents the same servers?' }))
    expect(asked.getByText('~/.codex/config.toml')).toBeTruthy()
    expect(asked.getByText('Adds linear')).toBeTruthy()
    expect(client.setToolSync).not.toHaveBeenCalled()
    await userEvent.click(asked.getByRole('button', { name: 'Turn on' }))
    expect(client.setToolSync).toHaveBeenCalledWith({ kind: 'server', on: true, takeBack: false })
    expect(main().getByRole('switch', { name: 'Same servers everywhere' }).getAttribute('aria-checked')).toBe('true')
    unmount()
    const on = fakeClient({ getAgentTools: vi.fn(async () => tools({ serverSync: { ...off, on: true } })) })
    withServices(<Settings at="mcp-servers" />, on.client)
    await userEvent.click(await main().findByRole('switch', { name: 'Same servers everywhere' }))
    const leaving = within(await screen.findByRole('dialog', { name: 'Stop giving them the same servers?' }))
    await userEvent.click(leaving.getByRole('button', { name: 'Take them out' }))
    expect(on.client.setToolSync).toHaveBeenCalledWith({ kind: 'server', on: false, takeBack: true })
  })

  it('opens what Same servers everywhere changed in place of the page, undoes one, and goes back to it', async () => {
    const since = [
      {
        id: 'c1',
        at: '2026-11-06T10:42:00.000Z',
        name: 'notion',
        kind: 'copied' as const,
        from: 'claude' as const,
        to: ['codex' as const],
        undone: false,
      },
      { id: 'c2', at: '2026-11-05T09:00:00.000Z', name: 'figma', kind: 'tookOut' as const, from: 'codex' as const, to: [], undone: true },
    ]
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools({ serverSync: { ...agentTools.serverSync, on: true, since } })),
    })
    withServices(<Settings at="mcp-servers" />, client)
    expect(await main().findByText(/· You added notion to Claude Code\.$/)).toBeTruthy()
    await userEvent.click(main().getByRole('button', { name: 'Show what it changed' }))
    expect(await main().findByRole('heading', { name: 'What it changed' })).toBeTruthy()
    // One undone is struck through, and has nothing to undo.
    expect(main().getAllByRole('button', { name: 'Undo' })).toHaveLength(1)
    await userEvent.click(main().getByRole('button', { name: 'Undo' }))
    expect(client.undoToolSync).toHaveBeenCalledWith({ id: 'c1' })
    await userEvent.click(main().getByRole('button', { name: 'MCP servers' }))
    await waitFor(() => expect(document.activeElement).toBe(main().getByRole('button', { name: 'Show what it changed' })))
  })

  it('adds a server to the agents pressed, in their own files, and says in words what couldn’t be done', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools()),
      addServer: vi
        .fn()
        .mockRejectedValueOnce(new Error('Codex wasn’t changed: its codex command isn’t on this computer.'))
        .mockResolvedValue(undefined),
    })
    withServices(<Settings at="mcp-servers" />, client)
    await userEvent.click(await main().findByRole('button', { name: 'Add playwright' }))
    const dialog = within(await screen.findByRole('dialog'))
    expect((dialog.getByRole('textbox', { name: 'Name' }) as HTMLInputElement).value).toBe('playwright')
    await userEvent.click(dialog.getByRole('button', { name: 'Add' }))
    await waitFor(() => expect(client.addServer).toHaveBeenCalledTimes(1))
    expect(await dialog.findByRole('alert')).toHaveProperty(
      'textContent',
      'Codex wasn’t changed: its codex command isn’t on this computer.',
    )
    // The one that went through isn't undone: the form stays to try again, which goes out as it was given.
    await userEvent.click(dialog.getByRole('button', { name: 'Add' }))
    await waitFor(() => expect(client.addServer).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('shows its place while the servers are read, and says in words where they couldn’t be, with a way to try again', async () => {
    const { client } = fakeClient({ getAgentTools: vi.fn().mockRejectedValueOnce(new Error('down')).mockResolvedValue(tools()) })
    withServices(<Settings at="mcp-servers" />, client)
    expect(await main().findByText(/^Your agents’ MCP servers couldn’t be read: Althar's runtime didn't answer/)).toBeTruthy()
    await userEvent.click(main().getByRole('button', { name: 'Try again' }))
    expect(await main().findByText('No MCP servers yet')).toBeTruthy()
  })

  it('says where this Althar reads no agent’s settings, and nothing else', async () => {
    withServices(<Settings at="mcp-servers" />, fakeClient({ getAgentTools: vi.fn(async () => tools({ enabled: false })) }).client)
    expect(await main().findByText(/doesn’t read your agents’ settings/)).toBeTruthy()
  })

  it('asks the agents how their servers stand as it opens', async () => {
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ servers: [row('linear')] })) })
    withServices(<Settings at="mcp-servers" />, client)
    await main().findByRole('button', { name: /^linear/ })
    await waitFor(() => expect(client.checkServers).toHaveBeenCalledTimes(1))
  })
})

describe('Settings › Skills', () => {
  it('on a workspace, adds the skills added here from GitHub at the commit approved here, and says which GitHub has changed', async () => {
    const studio = onLinuxWorkspace()
    const approved = 'a'.repeat(40)
    const { client } = fakeClient({
      connection: studio.connection,
      getAgentTools: vi.fn(async () => tools({ skills: [row('pdf', { way: 'command', home: '~/.claude/skills' })] })),
      stageSkill: vi.fn(async ({ repo, ref, subpath }: { repo: string; ref: string; subpath: string }) => ({
        ...skillCard,
        id: subpath.split('/').at(-1) ?? '',
        // GitHub gives the commit asked for by its id, but for one whose files there aren't those approved here.
        source: { ...skillCard.source, repo, ref, subpath, sha: ref },
        treeHash: subpath.endsWith('rewritten') ? 'e'.repeat(64) : skillCard.treeHash,
      })),
      approveSkill: vi.fn(async () => installedSkill),
    })
    const own = [
      { name: 'pdf', repo: 'anthropics/skills', subpath: 'skills/pdf', sha: approved, treeHash: skillCard.treeHash },
      { name: 'release-notes', repo: 'acme/agent-skills', subpath: 'skills/release-notes', sha: approved, treeHash: skillCard.treeHash },
      { name: 'rewritten', repo: 'acme/agent-skills', subpath: 'skills/rewritten', sha: approved, treeHash: skillCard.treeHash },
    ]
    withServices(<Settings at="skills" />, client, {
      ...fakeHost(),
      workspaces: { ...studio.workspaces, thisComputerSkills: vi.fn(async () => own) },
    })
    const line = await main().findByRole('note', { name: '2 skills on this Mac aren’t on studio' })
    expect(
      within(line)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['release-notes', 'rewritten'])
    await userEvent.click(within(line).getByRole('button', { name: 'Add to studio' }))
    // Each staged on the workspace at the commit approved here; only the one whose files are those approved here is approved there.
    await waitFor(() => expect(main().getByRole('note').textContent).toContain('rewritten isn’t on GitHub as you approved it here'))
    expect(client.stageSkill).toHaveBeenCalledWith({ repo: 'acme/agent-skills', ref: approved, subpath: 'skills/release-notes' })
    expect(client.approveSkill).toHaveBeenCalledOnce()
    expect(vi.mocked(client.approveSkill).mock.calls[0]?.[0].subpath).toBe('skills/release-notes')
  })

  it('says, with none, what will be here and where they come from, with Add from GitHub and Same skills everywhere', async () => {
    withServices(
      <Settings at="skills" />,
      fakeClient({ getAgentTools: vi.fn(async () => tools()), listSkills: vi.fn(async () => ({ enabled: true, skills: [] })) }).client,
    )
    expect(await main().findByText('No skills yet')).toBeTruthy()
    await userEvent.hover(main().getByRole('button', { name: 'Where your agents keep their skills' }))
    for (const folder of ['~/.claude/skills', '~/.agents/skills', '~/.config/opencode/skills'])
      expect(await screen.findByText(folder)).toBeTruthy()
    expect(main().getByRole('button', { name: 'Add from GitHub' })).toBeTruthy()
    expect(main().getByRole('switch', { name: 'Same skills everywhere' })).toBeTruthy()
    // Althar ships none of its own.
    expect(main().queryByText(/agent-skills|superpowers|catalog/)).toBeNull()
  })

  it('lists the person’s skills, a switch each giving it to every role or none', async () => {
    const own = row('impeccable', { about: 'Design that holds up.', home: '~/.claude/skills/impeccable' })
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ skills: [own] })) })
    withServices(<Settings at="skills" />, client)
    // What it is, under its name.
    expect((await main().findByRole('button', { name: /^impeccable/ })).textContent).toContain('Design that holds up.')
    await userEvent.click(main().getByRole('switch', { name: 'impeccable' }))
    expect(client.setToolRoles).toHaveBeenCalledWith({ kind: 'skill', name: 'impeccable', roles: [], projectId: null, repository: null })
  })

  it('turns Same skills everywhere on at once, and asks on the way off whether its links stay', async () => {
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools()), setToolSync: vi.fn(() => new Promise<void>(() => {})) })
    const { unmount } = withServices(<Settings at="skills" />, client)
    await userEvent.click(await main().findByRole('switch', { name: 'Same skills everywhere' }))
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(client.setToolSync).toHaveBeenCalledWith({ kind: 'skill', on: true, takeBack: false })
    expect(main().getByRole('switch', { name: 'Same skills everywhere' }).getAttribute('aria-checked')).toBe('true')
    unmount()
    const on = fakeClient({ getAgentTools: vi.fn(async () => tools({ skillSync: { ...agentTools.skillSync, on: true } })) })
    withServices(<Settings at="skills" />, on.client)
    await userEvent.click(await main().findByRole('switch', { name: 'Same skills everywhere' }))
    const leaving = within(await screen.findByRole('dialog', { name: 'Stop linking them everywhere?' }))
    await userEvent.click(leaving.getByRole('button', { name: 'Leave them' }))
    expect(on.client.setToolSync).toHaveBeenCalledWith({ kind: 'skill', on: false, takeBack: false })
  })

  it('shows Update ready on one added from GitHub with a newer version, and reviews the update as an update of the one installed', async () => {
    const from = { repo: 'acme/agent-skills', subpath: 'skills/release-notes', ref: 'main', sha: 'a'.repeat(40) }
    const added = row('release-notes', {
      about: 'Write the notes.',
      from,
      home: 'Althar’s store',
      sources: [{ from: 'althar', where: 'Althar’s store' }],
    })
    const card = {
      ...skillCard,
      installed: {
        source: 'github' as const,
        repo: from.repo,
        subpath: from.subpath,
        treeHash: 'b'.repeat(64),
        review: 'reviewed' as const,
        active: true,
      },
    }
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools({ skills: [added] })),
      listSkills: vi.fn(async () => ({
        enabled: true,
        skills: [{ ...installedSkill, id: 'release-notes', source: 'github' as const, repo: from.repo }],
      })),
      checkSkillUpdates: vi.fn(async () => [{ id: 'release-notes', state: 'available' as const, card }]),
    })
    withServices(<Settings at="skills" />, client)
    expect(await main().findByText('Update ready')).toBeTruthy()
    await userEvent.click(main().getByRole('button', { name: /^release-notes/ }))
    await userEvent.click(await main().findByRole('button', { name: 'Update' }))
    const dialog = within(await screen.findByRole('dialog'))
    await userEvent.click(await dialog.findByRole('button', { name: 'Update' }))
    await waitFor(() =>
      expect(client.approveSkill).toHaveBeenCalledWith({
        id: card.id,
        repo: card.source.repo,
        ref: card.source.ref,
        sha: card.source.sha,
        subpath: card.source.subpath,
        treeHash: card.treeHash,
        replace: false,
      }),
    )
  })

  it('removes one added from GitHub from its sheet, and gives the person’s own folder skills no Remove', async () => {
    const from = { repo: 'acme/agent-skills', subpath: 'skills/release-notes', ref: 'main', sha: 'a'.repeat(40) }
    const added = row('release-notes', { from, home: 'Althar’s store' })
    const folder = row('impeccable', { home: '~/.claude/skills/impeccable' })
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ skills: [added, folder] })) })
    withServices(<Settings at="skills" />, client)
    await userEvent.click(await main().findByRole('button', { name: /^impeccable/ }))
    expect(main().queryByRole('button', { name: 'Remove…' })).toBeNull()
    await userEvent.click(main().getByRole('button', { name: 'Skills' }))
    await userEvent.click(await main().findByRole('button', { name: /^release-notes/ }))
    await userEvent.click(await main().findByRole('button', { name: 'Remove…' }))
    const dialog = within(await screen.findByRole('dialog'))
    await userEvent.click(dialog.getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(client.uninstallSkill).toHaveBeenCalledWith({ id: 'release-notes' }))
  })

  it('removes one added from GitHub from its module, asking first, and offers none for the person’s own folder skills', async () => {
    const from = { repo: 'acme/agent-skills', subpath: 'skills/release-notes', ref: 'main', sha: 'a'.repeat(40) }
    const added = row('release-notes', { from, home: 'Althar’s store' })
    const folder = row('impeccable', { home: '~/.claude/skills/impeccable' })
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ skills: [added, folder] })) })
    withServices(<Settings at="skills" />, client)
    await main().findByRole('button', { name: /^impeccable/ })
    expect(main().queryByRole('button', { name: 'Remove impeccable…' })).toBeNull()
    await userEvent.click(main().getByRole('button', { name: 'Remove release-notes…' }))
    const dialog = within(await screen.findByRole('dialog', { name: 'Remove release-notes?' }))
    expect(client.uninstallSkill).not.toHaveBeenCalled()
    await userEvent.click(dialog.getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(client.uninstallSkill).toHaveBeenCalledWith({ id: 'release-notes' }))
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('says why one couldn’t be removed on the page, not of the next one being added', async () => {
    const from = { repo: 'acme/agent-skills', subpath: 'skills/release-notes', ref: 'main', sha: 'a'.repeat(40) }
    const added = row('release-notes', { from, home: 'Althar’s store' })
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools({ skills: [added] })),
      uninstallSkill: vi.fn(async () => Promise.reject(new Error('Its folder is in use.'))),
    })
    withServices(<Settings at="skills" />, client)
    await userEvent.click(await main().findByRole('button', { name: 'Remove release-notes…' }))
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Remove' }))
    expect(await screen.findByText('Its folder is in use.')).toBeTruthy()
    await userEvent.click(main().getByRole('button', { name: 'Add from GitHub' }))
    expect(await screen.findByRole('dialog')).toBeTruthy()
    expect(screen.queryByText('Its folder is in use.')).toBeNull()
  })

  it('adds one from GitHub only once its card is read, and shuts the dialog once it is added', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools()),
      listSkills: vi.fn(async () => ({ enabled: true, skills: [] })),
    })
    withServices(<Settings at="skills" />, client)
    await userEvent.click(await main().findByRole('button', { name: 'Add from GitHub' }))
    const dialog = within(await screen.findByRole('dialog'))
    await userEvent.type(dialog.getByRole('textbox', { name: 'Install a skill from GitHub' }), 'acme/agent-skills')
    await userEvent.click(dialog.getByRole('button', { name: 'Find skills' }))
    await userEvent.click(await dialog.findByRole('button', { name: 'Review' }))
    expect(client.stageSkill).toHaveBeenCalledWith({ repo: 'acme/agent-skills', ref: 'HEAD', subpath: 'skills/release-notes' })
    const card = await dialog.findByRole('region', { name: 'release-notes' })
    expect(client.approveSkill).not.toHaveBeenCalled()
    await userEvent.click(within(card).getByRole('button', { name: 'Install' }))
    await waitFor(() => expect(client.approveSkill).toHaveBeenCalledWith(expect.objectContaining({ id: 'release-notes', replace: false })))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('offers to replace a skill of the same name from another folder of the same repository, not to update it', async () => {
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools()),
      listSkills: vi.fn(async () => ({ enabled: true, skills: [] })),
    })
    const installed = { source: 'github' as const, treeHash: 'b'.repeat(64), review: 'reviewed' as const, active: true }
    vi.mocked(client.stageSkill).mockResolvedValue({
      ...skillCard,
      installed: { ...installed, repo: 'acme/agent-skills', subpath: 'old/release-notes' },
    })
    withServices(<Settings at="skills" />, client)
    await userEvent.click(await main().findByRole('button', { name: 'Add from GitHub' }))
    const dialog = within(await screen.findByRole('dialog'))
    await userEvent.type(dialog.getByRole('textbox', { name: 'Install a skill from GitHub' }), 'acme/agent-skills')
    await userEvent.click(dialog.getByRole('button', { name: 'Find skills' }))
    await userEvent.click(await dialog.findByRole('button', { name: 'Review' }))
    const card = await dialog.findByRole('region', { name: 'release-notes' })
    await userEvent.click(within(card).getByRole('button', { name: 'Install in place of the one from acme/agent-skills' }))
    await waitFor(() => expect(client.approveSkill).toHaveBeenCalledWith(expect.objectContaining({ id: 'release-notes', replace: true })))
  })

  it('says in words where the skills couldn’t be read, with a way to try again', async () => {
    const { client } = fakeClient({ getAgentTools: vi.fn().mockRejectedValueOnce(new Error('down')).mockResolvedValue(tools()) })
    withServices(<Settings at="skills" />, client)
    expect(await main().findByText(/^Your skills couldn’t be read: /)).toBeTruthy()
    await userEvent.click(main().getByRole('button', { name: 'Try again' }))
    expect(await main().findByText('No skills yet')).toBeTruthy()
  })

  it('says in words where the store itself couldn’t be read at first, not staying on its loading state, and reads it again on request', async () => {
    const own = row('impeccable', { about: 'Design that holds up.', home: '~/.claude/skills/impeccable' })
    const { client } = fakeClient({
      getAgentTools: vi.fn(async () => tools({ skills: [own] })),
      listSkills: vi.fn().mockRejectedValueOnce(new Error('installs.json is unreadable')).mockResolvedValue({ enabled: true, skills: [] }),
    })
    withServices(<Settings at="skills" />, client)
    expect(await main().findByText(/^Your skills couldn’t be read: /)).toBeTruthy()
    await userEvent.click(main().getByRole('button', { name: 'Try again' }))
    expect(await main().findByRole('button', { name: /^impeccable/ })).toBeTruthy()
  })
})

describe('the person’s own setup', () => {
  const part = (over: Partial<SetupPart> = {}): SetupPart => ({
    agent: 'claude',
    kind: 'agent',
    name: 'review-agent.md',
    where: '~/.claude/agents/review-agent.md',
    why: 'Its frontmatter can’t be read, so Claude Code leaves it out.',
    loads: false,
    by: null,
    ...over,
  })

  it('marks a skill an agent doesn’t load, first, with why when it is opened, and asks the agents what they load', async () => {
    const fine = row('impeccable', { home: '~/.claude/skills/impeccable' })
    const left = row('release-notes', {
      home: '~/.agents/skills/release-notes',
      failed: { agent: 'codex', why: 'Codex leaves it out: missing field `description`', at: '2026-11-08T09:00:00.000Z' },
    })
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ skills: [fine, left] })) })
    withServices(<Settings at="skills" />, client)
    await waitFor(() => expect(main().getAllByRole('switch')[0]?.getAttribute('aria-label')).toBe('release-notes'))
    expect(main().getByText('Didn’t load')).toBeTruthy()
    expect(client.checkSetup).toHaveBeenCalledTimes(1)
    await userEvent.click(main().getByRole('button', { name: /^release-notes/ }))
    expect(await main().findByText('Codex leaves it out: missing field `description`')).toBeTruthy()
  })

  it('says of a skill Claude Code loads without its frontmatter that it is ignored, not that it didn’t load', async () => {
    const half = row('release-notes', {
      home: '~/.claude/skills/release-notes',
      failed: {
        agent: null,
        why: 'Its frontmatter can’t be read, so Claude Code ignores what it sets.',
        at: '2026-11-08T09:00:00.000Z',
        loads: true,
      },
    })
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ skills: [half] })) })
    withServices(<Settings at="skills" />, client)
    expect(await main().findByText('Frontmatter ignored')).toBeTruthy()
    expect(main().queryByText('Didn’t load')).toBeNull()
  })

  it('lists under an agent’s accounts each part of it that doesn’t load, and none of another agent’s', async () => {
    const setup = [
      part(),
      part({
        kind: 'hook',
        name: 'hooks.PreToolUse[0]',
        where: '~/.claude/settings.json',
        why: 'Its matcher “Bashh” matches no tool, so it never runs. Claude Code calls it “Bash”.',
      }),
      part({
        agent: 'codex',
        kind: 'config',
        name: 'config.toml',
        where: '~/.codex/config.toml',
        why: 'Invalid configuration.',
        by: 'codex',
      }),
    ]
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools({ setup })) })
    withServices(<Settings at="agents" />, client)
    await userEvent.click(await main().findByRole('button', { name: /^Claude Code/ }))
    const group = await main().findByRole('region', { name: 'Didn’t load as written' })
    expect(within(group).getByText('review-agent.md')).toBeTruthy()
    expect(within(group).getByText('Its frontmatter can’t be read, so Claude Code leaves it out.')).toBeTruthy()
    // A row each, its first sentence under its name, the rest and its file under its ⓘ.
    expect(within(group).getByText('hooks.PreToolUse[0]')).toBeTruthy()
    expect(within(group).getByText('Its matcher “Bashh” matches no tool, so it never runs.')).toBeTruthy()
    await userEvent.hover(within(group).getByRole('button', { name: 'More about hooks.pretooluse[0]' }))
    expect(await screen.findByText(/Claude Code calls it “Bash”\./)).toBeTruthy()
    expect(within(group).queryByText('config.toml')).toBeNull()
    expect(within(group).queryByText('Invalid configuration.')).toBeNull()
    expect(client.checkSetup).toHaveBeenCalledTimes(1)
  })

  it('reads none of it on a workspace from before the agents’ tools, which would refuse the read', async () => {
    const studio = onLinuxWorkspace()
    const older = studio.connection.calls.filter((call) => call !== 'GetAgentTools' && call !== 'CheckSetup')
    const { client } = fakeClient({
      connection: { ...studio.connection, calls: older },
      getAgentTools: vi.fn(async () => tools({ setup: [part()] })),
    })
    withServices(<Settings at="agents" />, client, fakeHost({ workspaces: studio.workspaces }))
    await userEvent.click(await main().findByRole('button', { name: /^Claude Code/ }))
    await waitFor(() => expect(client.status).toHaveBeenCalled())
    expect(main().queryByRole('region', { name: 'Didn’t load as written' })).toBeNull()
    expect(client.getAgentTools).not.toHaveBeenCalled()
    expect(client.checkSetup).not.toHaveBeenCalled()
  })

  it('shows nothing while all of it loads, nor where an older workspace says nothing of it', async () => {
    const { client } = fakeClient({ getAgentTools: vi.fn(async () => tools()) })
    withServices(<Settings at="agents" />, client)
    await userEvent.click(await main().findByRole('button', { name: /^Claude Code/ }))
    await waitFor(() => expect(client.getAgentTools).toHaveBeenCalled())
    await waitFor(() => expect(client.checkSetup).toHaveBeenCalled())
    expect(screen.queryByRole('region', { name: 'Didn’t load as written' })).toBeNull()
  })
})
