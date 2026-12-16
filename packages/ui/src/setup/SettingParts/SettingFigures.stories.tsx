import type { Meta, StoryObj } from '@storybook/react-vite'

import { States } from '../../storybook/States'
import { SettingFigures } from './SettingFigures'

const meta = {
  title: 'Setup/SettingFigures',
  component: SettingFigures,
  parameters: { layout: 'padded' },
  args: {
    items: [
      { figure: 48, name: 'ran without asking' },
      { figure: 3, name: 'asked you' },
    ],
  },
} satisfies Meta<typeof SettingFigures>
export default meta
type Story = StoryObj<typeof meta>

/** A tally, as a few numbers in a line. */
export const Default: Story = {}

export const AllStates: Story = {
  render: () => (
    <States
      size="wide"
      cells={[
        {
          state: 'two',
          node: (
            <SettingFigures
              items={[
                { figure: 48, name: 'ran without asking' },
                { figure: 3, name: 'asked you' },
              ]}
            />
          ),
        },
        { state: 'with a foot', node: <SettingFigures items={[{ figure: 0, name: 'refused' }]} foot="In the last 14 days" /> },
      ]}
    />
  ),
}
