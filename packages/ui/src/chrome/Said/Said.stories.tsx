import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, within } from 'storybook/test'

import { Said } from './Said'

const meta = {
  title: 'Chrome/Said',
  component: Said,
  parameters: { layout: 'fullscreen' },
  args: { children: 'Link copied' },
  decorators: [(Story) => <div style={{ minHeight: 120 }}>{Story()}</div>],
} satisfies Meta<typeof Said>
export default meta
type Story = StoryObj<typeof meta>

/** What a press said, as it was made: read out, and gone by itself. */
export const LinkCopied: Story = {
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('status')).toHaveTextContent('Link copied')
  },
}

export const LinkCopiedDark: Story = { ...LinkCopied, globals: { theme: 'dark' } }

/** A press that failed, taken back. */
export const Failed: Story = { args: { children: 'Couldn’t copy the link', failed: true } }
