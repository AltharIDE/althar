import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { AgentCatalog } from './AgentCatalog'

const connection = {
  id: 'acp-goose',
  name: 'Goose',
  command: 'goose',
  args: ['acp'],
  mode: 'approve',
  readerMode: 'approve',
  modeOption: 'mode',
  modelOption: 'model',
  effortOption: null,
  held: {},
  registryId: 'goose',
  registryVersion: '1.59.1',
}
const meta = {
  title: 'Setup/AgentCatalog',
  component: AgentCatalog,
  parameters: { layout: 'padded' },
  args: {
    items: [
      {
        id: 'goose',
        name: 'Goose',
        description: 'An extensible engineering agent.',
        version: '1.59.1',
        guide: 'https://block.github.io/goose/',
        command: 'goose',
        args: ['acp'],
        mode: 'approve',
        readerMode: 'approve',
      },
      {
        id: 'gemini',
        name: 'Gemini CLI',
        description: 'Google’s agent for the terminal.',
        version: '0.21.0',
        guide: null,
        command: 'gemini',
        args: ['--experimental-acp'],
        mode: 'default',
        readerMode: 'plan',
      },
      {
        id: 'kiro',
        name: 'Kiro',
        description: 'An agent working from specs and steering files.',
        problem: 'Its reading mode lets it edit files without asking.',
        version: '1.2.0',
        guide: 'https://kiro.dev/',
        command: null,
        args: [],
        mode: null,
        readerMode: null,
      },
    ],
    connections: [],
    onRefresh: fn(),
    onSave: fn(),
    onCheck: fn(),
    onRemove: fn(),
    onGuide: fn(),
  },
} satisfies Meta<typeof AgentCatalog>
export default meta
type Story = StoryObj<typeof meta>
export const Empty: Story = {}
export const Connections: Story = {
  args: {
    connections: [
      { connection, state: 'ready', reason: null, version: '1.59.1' },
      { connection: { ...connection, id: 'acp-pi', name: 'Pi' }, state: 'checking', reason: null, version: null },
      {
        connection: { ...connection, id: 'acp-kiro', name: 'Kiro' },
        state: 'failed',
        reason: 'The reading mode allowed a file edit without approval. Edit the connection and check again.',
        version: null,
      },
    ],
  },
}

/** An agent's command added by hand, its session's options opened: what few agents need. */
export const AddACommand: Story = {
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Add command' }))
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Add an agent command' }))
    await userEvent.click(dialog.getByText('Session options'))
    await expect(dialog.getByRole('textbox', { name: 'Environment variables' })).toBeVisible()
  },
}

const browses: Story['play'] = async ({ canvasElement }) => {
  await userEvent.click(within(canvasElement).getByRole('button', { name: 'Browse agents' }))
  await within(canvasElement.ownerDocument.body).findByRole('dialog')
}

/** Browsed while the registry is first read: the agents' shapes hold their places. */
export const Browsing: Story = { args: { items: [], refreshing: true }, play: browses }

/** Read again, and the registry didn't answer: why, over the agents it gave last. */
export const BrowsingRefused: Story = { args: { problem: 'The ACP registry didn’t answer.' }, play: browses }
