import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { GITHUB } from '../../fixtures/work/outputs'
import { ChangeState, CheckState } from '../../foundations/vocabulary'
import { ChangeSet } from '../../outputs/ChangeSet/ChangeSet'
import { States } from '../../storybook/States'
import { MergeButton, mergeButtonText } from './MergeButton'

/*
 * Merge when checks pass, on a task's Change card in its Outputs only: the
 * board and Needs you don't offer it. While only its checks,
 * still running, stand in the way, it offers Merge when checks pass in
 * Merge's place, looking as Merge does. Pressed, it says
 * at once that it waits, with Don't merge beside it. A failed check or a
 * push sends it back, saying why; green, it merges.
 */

const meta = {
  title: 'Primitives/MergeButton/When checks pass',
  component: MergeButton,
  parameters: { layout: 'padded' },
  args: { onMerge: fn(), onLeave: fn() },
} satisfies Meta<typeof MergeButton>
export default meta
type Story = StoryObj<typeof meta>

const pr = [{ repo: 'meridian/api', number: 1191, url: 'https://github.com/meridian/api/pull/1191', files: [] }]
const TITLE = 'Return 409 when a refund idempotency key is reused'

type Stage = 'running' | 'waiting' | 'sent back' | 'merged'

const checksOf = (stage: Stage) =>
  [
    { id: 'lint', name: 'lint', state: CheckState.Passed },
    { id: 'unit', name: 'unit', state: CheckState.Passed },
    {
      id: 'e2e',
      name: 'e2e',
      state: stage === 'sent back' ? CheckState.Failed : stage === 'merged' ? CheckState.Passed : CheckState.Running,
    },
  ] as const

const BACK = 'Not merged: its checks failed.'

/** What its button is at each stage. */
const button = (stage: Stage, args: Story['args']) =>
  stage === 'running' ? (
    <MergeButton whenGreen onMerge={args?.onMerge} />
  ) : stage === 'waiting' ? (
    <MergeButton whenGreen standing="waiting" onLeave={args?.onLeave} />
  ) : null

/** As wide as it is in Outputs, beside what a task made: its buttons under its checks. */
const changeCard = (stage: Stage, args: Story['args']) => (
  <div style={{ maxWidth: 360 }}>
    <ChangeSet
      state={stage === 'merged' ? ChangeState.Merged : ChangeState.Ready}
      host={GITHUB}
      prs={pr}
      target="main"
      checks={[...checksOf(stage)]}
      {...(stage === 'sent back' ? { error: BACK } : {})}
      {...(stage === 'merged' ? {} : { actions: button(stage, args) })}
    />
  </div>
)

const placesAt = (stage: Stage, args: Story['args']) => (
  <States size="thread" cells={[{ state: `Change card, ${stage}`, node: changeCard(stage, args) }]} />
)

/** Its checks still running: Merge when checks pass in Merge's place, as Merge looks. */
export const Running: Story = {
  render: (args) => placesAt('running', args),
  play: async ({ args, canvasElement }) => {
    const [first] = within(canvasElement).getAllByRole('button', { name: mergeButtonText.whenGreen })
    if (first !== undefined) await userEvent.click(first)
    await expect(args.onMerge).toHaveBeenCalled()
  },
}

/** Pressed: it says at once that it waits, with Don't merge beside it to take it out again. */
export const Waiting: Story = {
  render: (args) => placesAt('waiting', args),
  play: async ({ args, canvasElement }) => {
    await expect(within(canvasElement).getAllByText(mergeButtonText.waiting).length).toBeGreaterThan(0)
    const [first] = within(canvasElement).getAllByRole('button', { name: mergeButtonText.leave })
    if (first !== undefined) await userEvent.click(first)
    await expect(args.onLeave).toHaveBeenCalled()
  },
}

/** A check failed: it came back unmerged, saying why. */
export const SentBack: Story = { render: (args) => placesAt('sent back', args) }

/** Green, the merge line merged it. */
export const Merged: Story = { render: (args) => placesAt('merged', args) }
