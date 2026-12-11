import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, within } from 'storybook/test'

import { ACCOUNTS, AGENT_TABS, CODEX_MODELS } from '../../fixtures/setup/setup'
import { Accounts } from '../Accounts/Accounts'
import { AgentTabList, AgentTabPanel, AgentTabs } from '../AgentTabs/AgentTabs'
import { ModelSwitches } from '../ModelSwitches/ModelSwitches'
import { InSettingsPage } from '../SettingParts/inSettingsPage'
import { OwnSetup, type OwnSetupPartView, type OwnSetupProps } from './OwnSetup'

/**
 * What of the person's own Claude Code setup it doesn't load as written, as the runtime says it: the agent's words,
 * else Althar's. Its settings.json loads, so its hooks and the plugins it turns on are read; one it skips whole is
 * `SkippedSettings`, where neither is.
 */
const CLAUDE_PARTS: readonly OwnSetupPartView[] = [
  {
    id: 'hook',
    name: 'hooks.PreToolUse[0]',
    where: '~/.claude/settings.json',
    why: 'Its matcher “Bashh” matches no tool, so it never runs. Claude Code calls it “Bash”.',
  },
  {
    id: 'agent',
    name: 'review-agent.md',
    where: '~/.claude/agents/review-agent.md',
    why: 'Its frontmatter can’t be read, so Claude Code leaves it out.',
  },
  {
    id: 'command',
    name: 'ship.md',
    where: '~/.claude/commands/ship.md',
    why: 'Its frontmatter can’t be read, so Claude Code ignores what it sets.',
  },
  {
    id: 'plugin',
    name: 'release-tools',
    where: '~/.claude/plugins/cache/charrette/release-tools/1.2.0/.claude-plugin/plugin.json',
    why: '“keywords” in its plugin.json is malformed, so Claude Code ignores it. The plugin still loads.',
  },
]

/* The chosen agent's tab as Settings › Agents puts it: its accounts, then what of the person's setup didn't load. */
function InTab({ parts, width = 760 }: Pick<OwnSetupProps, 'parts'> & { width?: number }) {
  const chosen = AGENT_TABS[0]!
  return (
    <div style={{ width }}>
      <AgentTabs value={chosen.id} onValueChange={fn()}>
        <div style={{ display: 'grid', gap: 16 }}>
          <AgentTabList label="Agents" agents={AGENT_TABS} />
          <AgentTabPanel
            agent={chosen}
            headingLevel={2}
            aside={<ModelSwitches agent={chosen.name} models={CODEX_MODELS} off={['gpt-5-mini']} onChange={fn()} />}
          >
            <Accounts agent={chosen.name} accounts={ACCOUNTS.slice(0, 2)} onSignIn={fn()} onAdd={fn()} />
            <OwnSetup parts={parts} />
          </AgentTabPanel>
        </div>
      </AgentTabs>
    </div>
  )
}

const meta = {
  title: 'Setup/OwnSetup',
  component: OwnSetup,
  parameters: { layout: 'padded' },
  args: { parts: CLAUDE_PARTS },
  render: (args) => <InTab parts={args.parts} />,
} satisfies Meta<typeof OwnSetup>
export default meta
type Story = StoryObj<typeof meta>

/** Under Claude Code's accounts: each part that didn't load, a row by its name with why; on a settings page, its file under its ⓘ. */
export const InAgentsTab: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const group = within(c.getByRole('region', { name: 'Didn’t load as written' }))
    for (const part of CLAUDE_PARTS) await expect(group.getByText(part.name)).toBeVisible()
    await expect(c.getByText('Its frontmatter can’t be read, so Claude Code leaves it out.')).toBeVisible()
    // Quiet: it is there to read, not announced.
    await expect(c.queryByRole('alert')).toBeNull()
  },
}

export const Dark: Story = { globals: { theme: 'dark' } }

/** On a settings page: the rows on a white panel, each a first sentence under its name and the rest, with its file, under its ⓘ. */
export const OnSettingsPage: Story = {
  render: (args) => (
    <InSettingsPage.Provider value>
      <InTab parts={args.parts} />
    </InSettingsPage.Provider>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Its matcher “Bashh” matches no tool, so it never runs.')).toBeVisible()
    await expect(c.getAllByRole('button', { name: /^More about/ })).toHaveLength(CLAUDE_PARTS.length)
  },
}

/** A settings file Claude Code skips whole, in its own words: what it sets, its hooks and plugins among them, isn't read. */
export const SkippedSettings: Story = {
  args: {
    parts: [
      {
        id: 'settings',
        name: 'settings.json',
        where: '~/.claude/settings.json',
        why: 'Claude Code skips the whole file: permissions.defaultMode: Invalid value. Expected one of: "acceptEdits", "auto", "bypassPermissions", "default", "dontAsk", "plan"',
      },
    ],
  },
}

/** Codex's own words, for its config.toml. */
export const Codex: Story = {
  args: {
    parts: [
      {
        id: 'config',
        name: 'config.toml',
        where: '~/.codex/config.toml',
        why: 'Invalid configuration; using defaults. ~/.codex/config.toml:2:10: unclosed table, expected `]`',
      },
    ],
  },
}

/** Where there is little room, the words wrap. */
export const Narrow: Story = { render: (args) => <InTab parts={args.parts} width={420} /> }

/** Everything loads: nothing shows. */
export const AllLoaded: Story = {
  args: { parts: [] },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).queryByRole('heading', { name: 'Didn’t load as written' })).toBeNull()
  },
}
