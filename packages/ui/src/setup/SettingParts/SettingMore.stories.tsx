import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, userEvent, within } from 'storybook/test'

import { States } from '../../storybook/States'
import { SettingMore } from './SettingMore'

const meta = {
  title: 'Setup/SettingMore',
  component: SettingMore,
  parameters: { layout: 'padded' },
  args: { label: 'Review bots and repository files', children: <p>What few people change.</p> },
} satisfies Meta<typeof SettingMore>
export default meta
type Story = StoryObj<typeof meta>

/** Folded under a quiet line; pressed, what it holds shows under it. */
export const Default: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Review bots and repository files' }))
    await expect(c.getByText('What few people change.')).toBeVisible()
  },
}

export const AllStates: Story = {
  render: () => (
    <States
      size="wide"
      cells={[
        { state: 'folded', node: <SettingMore label="More">What few people change.</SettingMore> },
        {
          state: 'open',
          node: (
            <SettingMore label="More" defaultOpen>
              What few people change.
            </SettingMore>
          ),
        },
      ]}
    />
  ),
}
