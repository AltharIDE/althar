import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, userEvent, within } from 'storybook/test'

import { States } from '../../storybook/States'
import { cutNote, SettingInfo } from './SettingInfo'

const meta = {
  title: 'Setup/SettingInfo',
  component: SettingInfo,
  parameters: { layout: 'padded' },
  args: { children: 'Agents may run these without asking, outside the sandbox.' },
} satisfies Meta<typeof SettingInfo>
export default meta
type Story = StoryObj<typeof meta>

/** An ⓘ beside a name; on hover or focus, the rest. */
export const Default: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.tab()
    await expect(c.getByRole('button', { name: 'More about this' })).toHaveFocus()
    await expect(cutNote('Short. And the rest.')).toEqual({ line: 'Short.', more: 'And the rest.' })
  },
}

export const AllStates: Story = {
  render: () => (
    <States
      cells={[
        { state: 'rest', node: <SettingInfo>The rest.</SettingInfo> },
        { state: 'hover', node: <SettingInfo>The rest.</SettingInfo> },
        { state: 'focus', node: <SettingInfo>The rest.</SettingInfo> },
      ]}
    />
  ),
}
