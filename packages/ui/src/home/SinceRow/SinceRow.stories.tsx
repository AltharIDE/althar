import type { Meta, StoryObj } from '@storybook/react-vite'
import { fn } from 'storybook/test'

import { SINCE } from '../../fixtures/home/home'
import { States, statesOn } from '../../storybook/States'
import { SinceRow } from './SinceRow'
import s from './SinceRow.stories.module.css'

const [OPENED, MOVED, FIXED, RESTARTED, ANSWERED] = SINCE
if (!OPENED || !MOVED || !FIXED || !RESTARTED || !ANSWERED) throw new Error('The demo needs what the loop did')
/* An item as its component takes it: without the id that keys it in a list. */
const strip = <T extends { id: string }>(item: T) => {
  const { id: _id, ...rest } = item
  return rest
}

const meta = {
  title: 'Home/SinceRow',
  component: SinceRow,
  decorators: [(Story) => <div className={s.width}>{Story()}</div>],
  args: strip(OPENED),
} satisfies Meta<typeof SinceRow>
export default meta
type Story = StoryObj<typeof meta>

/** A pull request opened while you were away. */
export const PullRequestOpened: Story = {}

/** Work moved to another agent at a usage limit. */
export const MovedAtALimit: Story = { args: strip(MOVED) }

/** A step that went quiet, started afresh. */
export const StartedAfresh: Story = { args: strip(RESTARTED) }

/** What happened to one task, by its name. */
export const OfATask: Story = { args: { ...strip(MOVED), task: 'rate-limit-refunds' } }

/** Something across every project, which names no project. */
export const Everywhere: Story = { args: strip(ANSWERED) }

/** Permission requests settled by coordinators while the person was away. */
export const CoordinatorDecisions: Story = {
  args: { icon: 'lock', what: 'Coordinator answered 3 permission asks', detail: 'within the projects’ rules', at: 'since 2h ago' },
}

/** It opens what it happened to: the task, or its pull request. What happened is the target, stretched over the row. */
export const Opening: Story = { args: { onOpen: fn() } }

/** What happened, with nothing more to say about it. */
export const WithoutDetail: Story = { args: { detail: undefined } }

export const AllStates: Story = {
  parameters: statesOn({ hover: '> div', focus: 'button', pressed: 'button' }),
  render: () => (
    <States
      size="thread"
      cells={[
        ...[OPENED, MOVED, FIXED, RESTARTED].map((event) => ({ state: event.what, node: <SinceRow {...strip(event)} /> })),
        { state: 'everywhere', node: <SinceRow {...strip(ANSWERED)} /> },
        { state: 'no detail', node: <SinceRow {...strip(OPENED)} detail={undefined} /> },
        { state: 'opens', node: <SinceRow {...strip(OPENED)} onOpen={fn()} /> },
        { state: 'hover', node: <SinceRow {...strip(OPENED)} onOpen={fn()} /> },
        { state: 'focus', node: <SinceRow {...strip(OPENED)} onOpen={fn()} /> },
      ]}
    />
  ),
}
