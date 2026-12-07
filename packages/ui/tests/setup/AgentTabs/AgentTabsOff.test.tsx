import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { AGENT_TABS } from '../../../src/fixtures/setup/setup'
import { AgentTabList, AgentTabPanel, AgentTabs } from '../../../src/setup/AgentTabs/AgentTabs'

/*
 * An agent the person turned off: its tab in its place, saying so and no longer that it needs them; its panel's switch,
 * off, turning it on again, with a line on what off means. Without a way to turn it, no switch.
 */

const OFF = AGENT_TABS.map((agent) => (agent.id === 'codex' ? { ...agent, off: true } : agent))

describe('an agent turned off', () => {
  it('says so on its tab, in its place, and not that it needs the person', () => {
    render(
      <AgentTabs value="claude-code" onValueChange={vi.fn()}>
        <AgentTabList label="Agents" agents={OFF} />
      </AgentTabs>,
    )
    expect(screen.getByRole('tab', { name: 'Codex, off' })).toBeInTheDocument()
    expect(screen.queryByRole('tab', { name: /needs you/ })).not.toBeInTheDocument()
  })

  it('is turned on and off by the switch in its panel’s head, which says what off means', async () => {
    const onUse = vi.fn()
    const off = OFF[1]!
    const { rerender } = render(
      <AgentTabs value="codex" onValueChange={vi.fn()}>
        <AgentTabPanel agent={off} onUse={onUse}>
          accounts
        </AgentTabPanel>
      </AgentTabs>,
    )
    const use = screen.getByRole('switch', { name: 'Use Codex' })
    expect(use).toHaveAttribute('aria-checked', 'false')
    expect(screen.getByText(/^No work goes to Codex: its models leave every picker/)).toBeVisible()
    await userEvent.click(use)
    expect(onUse).toHaveBeenCalledWith(true)
    rerender(
      <AgentTabs value="codex" onValueChange={vi.fn()}>
        <AgentTabPanel agent={{ ...off, off: false }} onUse={onUse}>
          accounts
        </AgentTabPanel>
      </AgentTabs>,
    )
    expect(screen.getByRole('switch', { name: 'Use Codex' })).toHaveAttribute('aria-checked', 'true')
    expect(screen.queryByText(/^No work goes to Codex/)).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('switch', { name: 'Use Codex' }))
    expect(onUse).toHaveBeenLastCalledWith(false)
    rerender(
      <AgentTabs value="codex" onValueChange={vi.fn()}>
        <AgentTabPanel agent={off}>accounts</AgentTabPanel>
      </AgentTabs>,
    )
    expect(screen.queryByRole('switch')).not.toBeInTheDocument()
  })
})
