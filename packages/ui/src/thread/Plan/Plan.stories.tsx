import type { Meta, StoryObj } from '@storybook/react-vite'

import { PlanState } from '../../foundations/vocabulary'
import { LONG_WORD, keepsIn } from '../../storybook/longWord'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { Plan } from './Plan'
import { States } from '../../storybook/States'

const meta = {
  title: 'Thread/Plan',
  component: Plan,
  decorators: [threadDecorator],
  args: {
    updated: 'just now',
    steps: [
      { id: 'p1', label: 'Find how charges apply the partner limit', state: PlanState.Done },
      { id: 'p2', label: 'Wrap the refund router in the same limiter', state: PlanState.Done },
      { id: 'p3', label: 'Test 429 and Retry-After on refunds', state: PlanState.Running },
      { id: 'p4', label: 'Update the API reference', state: PlanState.Queued },
    ],
  },
} satisfies Meta<typeof Plan>
export default meta
type Story = StoryObj<typeof meta>

export const InProgress: Story = {}

/** A step with nowhere to break breaks where its line ends. */
export const LongWord: Story = {
  args: { steps: [{ id: 'long', label: LONG_WORD, state: PlanState.Running }] },
  play: async ({ canvas }) => {
    await keepsIn(canvas.getByRole('list'))
  },
}

export const AllStates: Story = {
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'in progress', node: <Plan {...args} /> },
        { state: 'not started', node: <Plan updated={undefined} steps={args.steps.map((x) => ({ ...x, state: PlanState.Queued }))} /> },
        { state: 'finished', node: <Plan {...args} steps={args.steps.map((x) => ({ ...x, state: PlanState.Done }))} /> },
        { state: 'one step', node: <Plan steps={[{ id: 'p9', label: 'Read the refund router', state: PlanState.Running }]} /> },
      ]}
    />
  ),
}
