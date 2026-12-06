import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, within } from 'storybook/test'

import { PUBLISH } from '../../fixtures/home/home'
import { SCRIPT } from '../../fixtures/thread/longCommand'
import { TaskKind, TaskStatus } from '../../foundations/vocabulary'
import { NeedLine } from '../../home/NeedLine/NeedLine'
import { laneDecorator } from '../../storybook/lane'
import { BoardCard } from './BoardCard'

/* A permission that asks to run a long script: its command said once, in one short line, with the rest one click away. */

const meta = { title: 'Board/LongCommand', component: BoardCard, decorators: [laneDecorator] } satisfies Meta<typeof BoardCard>
export default meta
type Story = StoryObj<typeof meta>

/** On the board: the script's first command, marked as going on. The task shows it whole. */
export const OnTheBoard: Story = {
  args: {
    status: TaskStatus.Yours,
    kind: TaskKind.Change,
    word: 'Permission',
    at: '2m',
    title: 'Prototype: tasks waiting for a free agent',
    why: 'Wants to run',
    command: SCRIPT,
    onOpen: fn(),
  },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText(/^python3 - .*…$/)).toBeInTheDocument()
  },
}

/** On the home's list. */
export const OnTheHome: Story = {
  args: { status: TaskStatus.Yours, word: 'Permission', title: 'Prototype: tasks waiting for a free agent' },
  decorators: [(Story) => <div style={{ width: 640 }}>{Story()}</div>],
  render: () => (
    <NeedLine
      kind="Permission"
      project={PUBLISH.project}
      title="Prototype: tasks waiting for a free agent"
      command={SCRIPT}
      onOpen={fn()}
      actions={<span />}
    />
  ),
}
