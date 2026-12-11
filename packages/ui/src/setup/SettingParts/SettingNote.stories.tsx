import type { Meta, StoryObj } from '@storybook/react-vite'
import { fn } from 'storybook/test'

import { Button } from '../../primitives/Button/Button'
import { States } from '../../storybook/States'
import { SettingNote } from './SettingNote'

const meta = {
  title: 'Setup/SettingNote',
  component: SettingNote,
  parameters: { layout: 'padded' },
  args: { children: 'No tracker yet: tasks start from what you say.' },
} satisfies Meta<typeof SettingNote>
export default meta
type Story = StoryObj<typeof meta>

/** How a section stands, in a line. */
export const Default: Story = {}

export const AllStates: Story = {
  render: () => (
    <States
      size="wide"
      cells={[
        { state: 'plain', node: <SettingNote>No tracker yet: tasks start from what you say.</SettingNote> },
        {
          state: 'yours',
          node: (
            <SettingNote
              tone="yours"
              action={
                <Button size="small" onClick={fn()}>
                  Sign in
                </Button>
              }
            >
              GitHub waits on you: sign in again to push.
            </SettingNote>
          ),
        },
      ]}
    />
  ),
}
