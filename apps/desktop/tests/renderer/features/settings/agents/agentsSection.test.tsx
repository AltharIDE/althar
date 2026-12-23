import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { AgentStatus } from '@althar/contracts'

import type { Section } from '../../../../../src/renderer/features/settings/setting/sections'
import { SettingsPage } from '../../../../../src/renderer/features/settings/SettingsPage'
import { useStart } from '../../../../../src/renderer/features/start/useStart'
import { agents, fakeClient, models } from '../../../../fixtures'
import { withServices } from '../../../../render'

/*
 * Settings › Agents: the agents as modules, each opening in place of the page, with More agents giving way to it; a sign-in
 * under way lasting from the page to the agent and from one section to another; and an agent turned off saying so rather
 * than that it needs the person. Those Althar runs that aren't on the home are under More agents, to install.
 */

function Settings() {
  const [section, setSection] = useState<Section>('agents')
  return <SettingsPage start={useStart()} section={section} onSection={setSection} />
}

const nav = () => within(screen.getByRole('navigation', { name: 'Settings' }))
const agentsList = () => screen.findByRole('list', { name: 'Agents' })

describe('the agents, as modules', () => {
  it('opens one in place of the page and More agents, and comes back to both', async () => {
    withServices(<Settings />, fakeClient().client)
    await agentsList()
    expect(await screen.findByRole('region', { name: 'More agents' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /^Claude Code/ }))
    expect(screen.getByRole('heading', { name: 'Claude Code', level: 2 })).toBeTruthy()
    expect(screen.getByRole('region', { name: 'Accounts' })).toBeTruthy()
    expect(screen.getByRole('region', { name: 'Models' })).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'More agents' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'All agents' }))
    expect(await agentsList()).toBeTruthy()
    expect(screen.getByRole('region', { name: 'More agents' })).toBeTruthy()
  })

  it('keeps a sign-in under way from the page to the agent, and from one section to another', async () => {
    withServices(<Settings />, fakeClient().client)
    await userEvent.click(within(await agentsList()).getByRole('button', { name: /^OpenCode/ }))
    await userEvent.click(within(screen.getByRole('list', { name: 'OpenCode accounts' })).getByRole('button', { name: 'Sign in' }))
    // Back to every agent: its module says it is signing in.
    await userEvent.click(screen.getByRole('button', { name: 'All agents' }))
    expect(within(await agentsList()).getByRole('button', { name: /^OpenCode\s*Signing in…/ })).toBeTruthy()
    // Away and back: it opens again on the sign-in under way.
    await userEvent.click(nav().getByRole('button', { name: 'Skills' }))
    await userEvent.click(nav().getByRole('button', { name: /^Agents/ }))
    expect(await screen.findByRole('heading', { name: 'OpenCode', level: 2 })).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'More agents' })).toBeNull()
  })

  it('opens on all of them again as the section does, where nothing is signing in', async () => {
    withServices(<Settings />, fakeClient().client)
    await userEvent.click(within(await agentsList()).getByRole('button', { name: /^Codex/ }))
    expect(screen.getByRole('heading', { name: 'Codex', level: 2 })).toBeTruthy()
    await userEvent.click(nav().getByRole('button', { name: 'Skills' }))
    await userEvent.click(nav().getByRole('button', { name: /^Agents/ }))
    expect(await agentsList()).toBeTruthy()
    expect(screen.queryByRole('heading', { name: 'Codex', level: 2 })).toBeNull()
  })

  it('says an agent turned off is off, not that its account needs signing in again', async () => {
    const { client } = fakeClient({
      getModels: vi.fn(async () => models.map((offered) => ({ ...offered, off: offered.agentId === 'opencode' }))),
    })
    withServices(<Settings />, client)
    const opencode = agents.find((agent) => agent.id === 'opencode')
    expect(opencode?.accounts.some((account) => account.signIn === 'signed_out')).toBe(true)
    await waitFor(async () => expect(within(await agentsList()).getByRole('button', { name: /^OpenCode\s*Off/ })).toBeTruthy())
    expect(within(await agentsList()).queryByRole('button', { name: /^OpenCode\s*Signed out/ })).toBeNull()
    expect(screen.getByRole('switch', { name: 'Use OpenCode' }).getAttribute('aria-checked')).toBe('false')
  })

  it('puts the agents not on this Mac under More agents, the easiest to have first, each with its way to have it', async () => {
    const codex = agents.find((agent) => agent.id === 'codex')!
    const away = (id: string, name: string, more: Partial<AgentStatus>): AgentStatus => ({
      ...codex,
      id,
      name,
      installed: false,
      accounts: [],
      download: null,
      guide: null,
      ...more,
    })
    const status = vi.fn(async () => ({
      apiVersion: 1,
      appVersion: '0.0.0',
      agents: [
        ...agents,
        away('mistral-vibe', 'Mistral Vibe', { guide: 'https://github.com/mistralai/mistral-vibe' }),
        away('antigravity', 'Google Antigravity', { download: null, noBuild: true }),
        away('copilot', 'GitHub Copilot CLI', {
          download: { size: '38 MB', installing: false, pinned: null },
          guide: 'https://gh.io/copilot-install',
        }),
      ],
    }))
    // The download runs on until the test ends, so the module is seen downloading.
    const { client } = fakeClient({ status, installAgent: vi.fn(() => new Promise<void>(() => {})) })
    withServices(<Settings />, client)
    const toInstall = await screen.findByRole('list', { name: 'Agents to install' })
    expect(within(await agentsList()).queryByRole('button', { name: /^Mistral Vibe/ })).toBeNull()
    expect(
      within(toInstall)
        .getAllByRole('button', { name: /^(GitHub|Mistral|Google)/ })
        .map((one) => one.textContent),
    ).toEqual(['GitHub Copilot CLIAbout 38 MB', 'Mistral VibeMistral AI', 'Google AntigravityGoogle · no build for this Mac'])
    // Its maker's guide, where Althar doesn't download it; nothing to press where there is no build.
    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    await userEvent.click(within(toInstall).getByRole('button', { name: 'How to install Mistral Vibe' }))
    expect(open).toHaveBeenCalledWith('https://github.com/mistralai/mistral-vibe', '_blank')
    open.mockRestore()
    expect(within(toInstall).queryByRole('button', { name: /(Download|How to install) Google Antigravity/ })).toBeNull()
    // Althar's own download, pressed right there: it says so at once.
    await userEvent.click(within(toInstall).getByRole('button', { name: 'Download GitHub Copilot CLI' }))
    expect(client.installAgent).toHaveBeenCalledWith({ agentId: 'copilot' })
    expect(within(toInstall).getByRole('button', { name: /^GitHub Copilot CLI\s*Downloading…/ })).toBeTruthy()
    expect(within(toInstall).getByRole('button', { name: 'Download GitHub Copilot CLI' }).getAttribute('aria-busy')).toBe('true')
    // Pressed, one opens in place to its page.
    await userEvent.click(within(toInstall).getByRole('button', { name: /^Mistral Vibe/ }))
    expect(screen.getByRole('region', { name: 'Mistral Vibe isn’t on this Mac' })).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'More agents' })).toBeNull()
  })
})
