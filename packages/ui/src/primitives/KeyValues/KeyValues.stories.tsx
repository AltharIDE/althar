import type { Meta, StoryObj } from '@storybook/react-vite'

import { LONG_WORD, keepsIn } from '../../storybook/longWord'
import { States } from '../../storybook/States'
import { KeyValues } from './KeyValues'

const meta = {
  title: 'Primitives/KeyValues',
  component: KeyValues,
  args: {
    items: [
      ['Needs', 'Deploying to staging, which this run was not given'],
      ['Budget', 'About $3 more, within the project’s monthly limit'],
    ],
  },
} satisfies Meta<typeof KeyValues>
export default meta
type Story = StoryObj<typeof meta>

/** A value with nowhere to break, such as a path, breaks where its column ends. */
export const LongWord: Story = {
  args: { items: [['Needs', LONG_WORD]] },
  play: async ({ canvas }) => {
    await keepsIn(canvas.getByRole('term').closest('dl')!)
  },
}

/** Narrow keys: a narrower key column, for short keys. */
export const AllStates: Story = {
  render: (args) => (
    <States
      size="wide"
      cells={[
        { state: 'two', node: <KeyValues {...args} /> },
        { state: 'narrow keys', node: <KeyValues {...args} keyWidth={64} /> },
        { state: 'one', node: <KeyValues items={[['Status', '200 OK']]} /> },
        {
          state: 'long value',
          node: (
            <KeyValues items={[['Why', 'A value long enough to wrap onto a second line, which stays in its own column under itself.']]} />
          ),
        },
      ]}
    />
  ),
}
