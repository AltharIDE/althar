import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { READY, READY_TWO_REPOS } from '../../fixtures/work/board'
import { States, statesOn } from '../../storybook/States'
import { cardStates, laneDecorator } from '../../storybook/lane'
import { AcceptCard } from './AcceptCard'

const meta = {
  title: 'Board/AcceptCard',
  component: AcceptCard,
  decorators: [laneDecorator],
  args: { ...READY, onOpen: fn() },
} satisfies Meta<typeof AcceptCard>
export default meta
type Story = StoryObj<typeof meta>

export const OneRepository: Story = {}
/** A change across two repositories: one pull request each, merged in order. */
export const TwoRepositories: Story = { args: READY_TWO_REPOS }
export const Current: Story = { args: { current: true } }
/** Work with no pull request, as where no code host is connected: its branch, and no checks. */
export const OnItsBranch: Story = {
  args: { prs: [], branch: { name: 'althar/add-a-retry', add: 48, del: 9 }, checks: undefined },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('althar/add-a-retry')).toBeInTheDocument()
    await expect(within(canvasElement).queryByText(/checks? passed/)).not.toBeInTheDocument()
  },
}
/** The pull requests, as a host that doesn't count their lines gives them. */
const UNCOUNTED = (READY.prs ?? []).map(({ repo, number }) => ({ repo, number }))

/** A host that doesn't count a pull request's lines: no size, rather than +0 −0. */
export const LinesUncounted: Story = {
  args: { prs: UNCOUNTED },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).queryByText('+0')).not.toBeInTheDocument()
    await expect(within(canvasElement).getByText(UNCOUNTED[0]?.repo ?? '')).toBeInTheDocument()
  },
}
/** Its lead couldn't resolve a conflict with the default branch, so it's yours before it can be accepted: the kind is Stuck, and the card says why. */
const HANDED_BACK = 'The lead couldn’t resolve the conflict with main, in README.md. The merge of origin/main isn’t committed.'

export const HandedBack: Story = {
  args: { note: HANDED_BACK, text: { kind: 'Stuck' } },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Stuck')).toBeInTheDocument()
    await expect(within(canvasElement).getByText(HANDED_BACK)).toBeInTheDocument()
    await expect(within(canvasElement).queryByText('Ready to accept')).not.toBeInTheDocument()
  },
}
/** A pull request no checks ran on. */
export const NoChecks: Story = {
  args: { checks: 0 },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('No checks ran')).toBeInTheDocument()
  },
}

export const Opening: Story = {
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: READY.title }))
    await expect(args.onOpen).toHaveBeenCalledOnce()
  },
}

export const AllStates: Story = {
  parameters: statesOn(cardStates),
  render: (args) => (
    <States
      size="wide"
      cells={[
        { state: 'one repository', node: <AcceptCard {...args} /> },
        { state: 'two repositories', node: <AcceptCard {...args} {...READY_TWO_REPOS} /> },
        { state: 'current', node: <AcceptCard {...args} current /> },
        { state: 'handed back', node: <AcceptCard {...args} note={HANDED_BACK} text={{ kind: 'Stuck' }} /> },
        { state: 'lines uncounted', node: <AcceptCard {...args} prs={UNCOUNTED} /> },
        { state: 'nothing opens it', node: <AcceptCard {...args} onOpen={undefined} /> },
        { state: 'hover', node: <AcceptCard {...args} /> },
        { state: 'focus', node: <AcceptCard {...args} /> },
      ]}
    />
  ),
}
