import type { Meta, StoryObj } from '@storybook/react-vite'
import type { CSSProperties, ReactNode } from 'react'
import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import { Issue } from '../../coordinator/Issue/Issue'
import { CODEX, OPUS } from '../../fixtures/world/models'
import { Brand } from '../../foundations/brands/brands'
import { GraphNodeState, Verdict } from '../../foundations/vocabulary'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { States } from '../../storybook/States'
import { AltharLine } from '../AltharLine/AltharLine'
import { Markdown } from '../Markdown/Markdown'
import { Reviewer } from '../Reviewer/Reviewer'
import { StepGraph, type StepGraphLane, type StepGraphRound, type StepGraphStep } from './StepGraph'

const LANES: StepGraphLane[] = [
  { id: 'lead', who: { kind: 'model', model: OPUS }, lead: true },
  { id: 'reviewer', who: { kind: 'model', model: CODEX } },
  { id: 'althar', who: { kind: 'althar', name: 'Althar' } },
]

const ASKED: StepGraphRound = { id: 'r1', by: 'You asked', said: 'Retry the checkout call when the payment provider times out.' }
const FOLLOWED: StepGraphRound = {
  id: 'r2',
  by: 'You followed up',
  after: '17h later',
  said: 'The retry should back off, and give up after three tries with a message the shopper can act on.',
}

type Step = Omit<StepGraphStep, 'round'> & { round?: string }
const step = (id: string, lane: string, label: string, state: GraphNodeState, extra: Partial<Step> = {}): StepGraphStep => ({
  id,
  lane,
  round: 'r1',
  label,
  state,
  ...extra,
})

const SIMPLE: StepGraphStep[] = [
  step('implement', 'lead', 'Implement', GraphNodeState.Done, { corner: '24m' }),
  step('review-1', 'reviewer', 'Review 1', GraphNodeState.Done, { corner: '2m', outcome: '2 findings', warn: true }),
  step('settle-1', 'lead', 'Settle', GraphNodeState.Done, { corner: '6m', outcome: '2 settled' }),
  step('review-2', 'reviewer', 'Review 2', GraphNodeState.Done, { corner: '1m', outcome: 'Passed' }),
  step('publish', 'althar', 'Pull request', GraphNodeState.Done, { corner: '9s', outcome: 'Draft #229' }),
]

const LOOP: StepGraphStep[] = [
  step('implement', 'lead', 'Implement', GraphNodeState.Done, { corner: '55m' }),
  step('review-1', 'reviewer', 'Review 1', GraphNodeState.Done, { corner: '2m', outcome: '3 findings', warn: true }),
  step('settle-1', 'lead', 'Settle', GraphNodeState.Done, { corner: '37m', outcome: '3 settled' }),
  step('review-2', 'reviewer', 'Review 2', GraphNodeState.Done, { corner: '2m', outcome: '1 finding', warn: true }),
  step('settle-2', 'lead', 'Settle', GraphNodeState.Now, { corner: '7m' }),
  step('review-3', 'reviewer', 'Review 3', GraphNodeState.Next, { corner: 'next' }),
  step('publish', 'althar', 'Pull request', GraphNodeState.Next, { corner: 'next' }),
]

const report = (id: string) => <p style={{ margin: 0 }}>{`The report of ${id}: what it found, what it did, and its summary.`}</p>

const frame: CSSProperties = { width: '100%', height: 460, border: '1px solid var(--line)', borderRadius: 10, overflow: 'hidden' }

const meta = {
  title: 'Thread/StepGraph',
  component: StepGraph,
  args: { lanes: LANES, rounds: [ASKED], steps: SIMPLE, detail: report, onRound: fn() },
  // each story in a graph's frame; a grid frames each of its cells itself
  decorators: [(Story, { parameters }) => (parameters.grid === true ? Story() : <div style={frame}>{Story()}</div>)],
  parameters: { layout: 'padded' },
} satisfies Meta<typeof StepGraph>
export default meta
type Story = StoryObj<typeof meta>

/** Implemented, reviewed, settled, reviewed again, its pull request open: everything done, the whole task in view. */
export const Simple: Story = {}

/** The review loop: the lead and the reviewer hand the work back and forth; the lead settles the second review. */
export const ReviewLoop: Story = { args: { steps: LOOP } }

const VAT_REPORT = (id: string) => {
  const wrap = (body: ReactNode) => (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 10, minWidth: 0 }}>
      {body}
      <ActionButton size="small" trailingIcon="arrow" style={{ alignSelf: 'flex-start' }} onClick={fn()}>
        Show in the conversation
      </ActionButton>
    </div>
  )
  if (id === 'implement')
    return wrap(
      <Markdown source="Looked up the VAT rate at the invoice’s tax date instead of today’s, and covered intra-EU reverse charge in `invoices/pdf/vat.ts`." />,
    )
  if (id === 'review-1')
    return wrap(
      <>
        <AltharLine>
          Reviewed with <code>REVIEW.md</code> from <code>main</code>.
        </AltharLine>
        <Reviewer
          verdict={Verdict.Changes}
          onOpen={fn()}
          findings={[
            {
              id: 'v1',
              weight: 'major',
              at: 'src/invoices/pdf/vat.ts:44',
              title: 'Credit notes still read the current rate',
              claim: 'Use the original invoice’s tax date when rendering a credit note PDF.',
            },
            {
              id: 'v2',
              weight: 'minor',
              at: 'src/invoices/pdf/vat.test.ts:88',
              title: 'Freeze the clock around midnight UTC',
              claim: 'A run across midnight will cross the rate boundary.',
            },
          ]}
        />
      </>,
    )
  if (id === 'settle-1')
    return wrap(
      <Markdown
        source={[
          'Settled both findings before the second pass:',
          '- `vat.ts`: credit notes now read `originalInvoice.taxDate`',
          '- `vat.test.ts`: pinned the clock to `2026-11-02T23:59:50Z`',
        ].join('\n')}
      />,
    )
  if (id === 'review-2')
    return wrap(
      <>
        <AltharLine>
          Reviewed with <code>REVIEW.md</code> from <code>main</code>.
        </AltharLine>
        <Reviewer verdict={Verdict.Pass} findings={[]} />
        <Markdown source="Credit notes and rate boundaries both hold. Ready for a pull request." />
      </>,
    )
  return wrap(
    <>
      <AltharLine>Opened PR #1214.</AltharLine>
      <Issue
        mark={Brand.GitHub}
        source="GitHub"
        id="PR #1214"
        title="Fix the VAT rate on EU invoice PDFs"
        href="https://github.com/kestrel/api/pull/1214"
        meta="kestrel/api · Draft"
      />
    </>,
  )
}

/** A whole task as the README shows it: implemented, reviewed, settled, reviewed again until it passes, then its draft pull request. */
export const RoundUntilClean: Story = {
  args: {
    rounds: [
      { id: 'r1', by: 'You asked', said: 'EU customers are seeing the wrong VAT rate on their invoice PDFs since Monday. Can you fix it?' },
    ],
    steps: [
      step('implement', 'lead', 'Implement', GraphNodeState.Done, { corner: '21m' }),
      step('review-1', 'reviewer', 'Review 1', GraphNodeState.Done, { corner: '3m', outcome: '2 findings', warn: true }),
      step('settle-1', 'lead', 'Settle', GraphNodeState.Done, { corner: '8m', outcome: '2 settled' }),
      step('review-2', 'reviewer', 'Review 2', GraphNodeState.Done, { corner: '2m', outcome: 'Passed' }),
      step('publish', 'althar', 'Pull request', GraphNodeState.Done, { corner: '9s', outcome: 'Draft #1214' }),
    ],
    detail: VAT_REPORT,
  },
}

/** A clean three-step pass: implemented by the lead, reviewed by another lab, and its pull request open. */
export const CleanPass: Story = {
  args: {
    rounds: [
      { id: 'r1', by: 'You asked', said: 'EU customers are seeing the wrong VAT rate on their invoice PDFs since Monday. Can you fix it?' },
    ],
    steps: [
      step('implement', 'lead', 'Implement', GraphNodeState.Done, { corner: '14m' }),
      step('review-2', 'reviewer', 'Review', GraphNodeState.Done, { corner: '2m', outcome: 'Passed' }),
      step('publish', 'althar', 'Pull request', GraphNodeState.Done, { corner: '9s', outcome: 'Draft #1214' }),
    ],
    detail: VAT_REPORT,
  },
  decorators: [(Story) => <div style={{ width: '100vw', height: '100vh', overflow: 'hidden' }}>{Story()}</div>],
  parameters: { layout: 'fullscreen', grid: true },
}

/** A command waits for the person to allow it, mid-step: the step, and the line into it, in their colour. */
export const AsksYou: Story = {
  args: {
    steps: [
      step('implement', 'lead', 'Implement', GraphNodeState.Waiting, { corner: 'asks you', outcome: 'A command to allow' }),
      step('review-1', 'reviewer', 'Review 1', GraphNodeState.Next, { corner: 'next' }),
      step('publish', 'althar', 'Pull request', GraphNodeState.Next, { corner: 'next' }),
    ],
  },
}

/** Its review waits for a free place among the agents this machine runs at once. */
export const WaitsForAnAgent: Story = {
  args: {
    steps: [
      step('implement', 'lead', 'Implement', GraphNodeState.Done, { corner: '18m' }),
      step('review-1', 'reviewer', 'Review 1', GraphNodeState.Held, { corner: 'waits for an agent' }),
      step('publish', 'althar', 'Pull request', GraphNodeState.Next, { corner: 'next' }),
    ],
  },
}

/** A follow-up whose review never reported: it needs the person. */
export const Stuck: Story = {
  args: {
    rounds: [ASKED, FOLLOWED],
    steps: [
      ...SIMPLE,
      step('follow-up', 'lead', 'Follow-up', GraphNodeState.Done, { round: 'r2', corner: '19m' }),
      step('review-3', 'reviewer', 'Review 1', GraphNodeState.Waiting, { round: 'r2', corner: 'stuck', outcome: 'Needs you' }),
    ],
  },
}

/** Its pull request merged; a message sent it back to work, which ships again in a new pull request. */
export const BackAfterMerge: Story = {
  args: {
    rounds: [ASKED, { ...FOLLOWED, after: '2 days later' }],
    steps: [
      ...SIMPLE.slice(0, 4),
      step('publish', 'althar', 'Pull request', GraphNodeState.Done, { corner: '9s', outcome: '#229 merged' }),
      step('follow-up', 'lead', 'Follow-up', GraphNodeState.Now, { round: 'r2', corner: '3m' }),
      step('review-3', 'reviewer', 'Review 1', GraphNodeState.Next, { round: 'r2', corner: 'next' }),
      step('publish-2', 'althar', 'Pull request', GraphNodeState.Next, { round: 'r2', corner: 'next' }),
    ],
  },
}

/** A quick task made a change mid-work: what the change put in is dashed in cobalt until it runs, and its marker says so. */
export const StepsChanged: Story = {
  args: {
    rounds: [{ ...ASKED, changed: 'Review and Pull request added' }],
    steps: [
      step('implement', 'lead', 'Implement', GraphNodeState.Now, { corner: '1m' }),
      step('review-1', 'reviewer', 'Review 1', GraphNodeState.Added, { corner: 'added' }),
      step('publish', 'althar', 'Pull request', GraphNodeState.Added, { corner: 'added' }),
    ],
  },
}

/** Reviewed three times with a finding still open: a fourth review needs the person’s say, answered in its popover. */
export const ChangeAsksYou: Story = {
  args: {
    steps: [
      ...LOOP.slice(0, 4),
      step('settle-2', 'lead', 'Settle', GraphNodeState.Done, { corner: '1m', outcome: '1 settled' }),
      step('review-3', 'reviewer', 'Review 3', GraphNodeState.Done, { corner: '1m', outcome: '1 finding', warn: true }),
      step('settle-3', 'lead', 'Settle', GraphNodeState.Done, { corner: '1m', outcome: '1 settled' }),
      step('review-4', 'reviewer', 'Review 4', GraphNodeState.Proposed, { corner: 'your say', outcome: 'Needs you' }),
      step('publish', 'althar', 'Pull request', GraphNodeState.Next, { corner: 'next' }),
    ],
  },
}

/** Without reports to open, a card is no control, and a marker without a way to the conversation only shows what was said. */
export const NothingToOpen: Story = {
  args: { detail: undefined, onRound: undefined },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('button', { name: /Implement/ })).toBeNull()
    await expect(c.queryByRole('button', { name: /You asked/ })).toBeNull()
  },
}

/** Drawn smaller, as in the welcome’s picture, its markers have the room their words take. */
export const DrawnSmaller: Story = {
  args: { rounds: [{ ...ASKED, after: '17h later' }] },
  decorators: [(Story) => <div style={{ height: '100%', scale: '0.6' }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const asked = await within(canvasElement).findByRole('button', { name: /^You asked/ })
    const by = within(asked).getByText('You asked')
    await expect(by.scrollWidth).toBeLessThanOrEqual(by.clientWidth)
  },
}

/** Held by its ground and dragged: it goes with the pointer. */
export const Dragged: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await c.findByRole('button', { name: /Review 2/ })
    const ground = c.getByRole('region')
    const box = ground.getBoundingClientRect()
    const at = { clientX: box.left + 24, clientY: box.bottom - 24 }
    await userEvent.pointer([
      { keys: '[MouseLeft>]', target: ground, coords: at },
      { target: ground, coords: { clientX: at.clientX + 60, clientY: at.clientY - 40 } },
    ])
  },
}

/** A card opens its report beside it, and Escape closes it again, giving focus back to the card. */
export const OpensAReport: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const card = await c.findByRole('button', { name: /Review 2/ })
    await userEvent.click(card)
    const panel = await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Review 2' })
    await expect(panel).toHaveTextContent('The report of review-2')
    await userEvent.keyboard('{Escape}')
    await waitFor(() => expect(within(canvasElement.ownerDocument.body).queryByRole('dialog')).toBeNull())
    await expect(card).toHaveFocus()
  },
}

/** A marker goes to what started its round, in the conversation. */
export const GoesToWhatWasSaid: Story = {
  args: { rounds: [ASKED, FOLLOWED], steps: BackAfterMerge.args?.steps ?? [] },
  play: async ({ args, canvasElement }) => {
    await userEvent.click(await within(canvasElement).findByRole('button', { name: /You followed up/ }))
    await expect(args.onRound).toHaveBeenCalledWith('r2')
  },
}

/** The canvas moves from its own keys: plus zooms in and minus out again, and the zoom it is at is said. */
export const Keyboard: Story = {
  args: { steps: LOOP },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const canvas = await c.findByRole('region', { name: 'The task’s steps' })
    canvas.focus()
    const percent = () => within(c.getByRole('group', { name: 'Zoom' })).getByText(/%$/).textContent
    const before = percent()
    await userEvent.keyboard('+')
    await waitFor(() => expect(percent()).not.toBe(before))
    await userEvent.keyboard('-')
    await waitFor(() => expect(percent()).toBe(before))
  },
}

const MANY_ROUNDS: StepGraphRound[] = [
  ASKED,
  { id: 'r2', by: 'You followed up', after: '57m later', said: 'Also keep the retry count in the log.' },
  { id: 'r3', by: 'You followed up', after: '17h later', said: 'Make it three tries, not five.' },
  { id: 'r4', by: 'From the coordinator', after: '2d later', said: 'The reviewer found a conflict on main.' },
]
const roundStep = (id: string, lane: string, round: string, state: GraphNodeState) => step(id, lane, id, state, { round, corner: '3m' })
const ROUND_STEPS: StepGraphStep[] = [
  step('implement', 'lead', 'Implement', GraphNodeState.Done, { corner: '55m' }),
  step('review-1', 'reviewer', 'Review 1', GraphNodeState.Done, { corner: '2m' }),
  step('settle-1', 'lead', 'Settle', GraphNodeState.Done, { corner: '6m' }),
  step('review-2', 'reviewer', 'Review 2', GraphNodeState.Done, { corner: '2m' }),
  step('publish', 'althar', 'Pull request', GraphNodeState.Done, { corner: '9s' }),
  roundStep('fix-a', 'lead', 'r2', GraphNodeState.Done),
  roundStep('check-a', 'reviewer', 'r2', GraphNodeState.Done),
  roundStep('fix-b', 'lead', 'r3', GraphNodeState.Done),
  roundStep('fix-c', 'lead', 'r4', GraphNodeState.Now),
]

/** Panned so the first round's start is off to the left: its marker holds at the edge until the next one pushes it out. */
export const PinnedMeetsNext: Story = {
  args: { rounds: MANY_ROUNDS, steps: ROUND_STEPS },
  play: async ({ canvasElement }) => {
    const canvas = await within(canvasElement).findByRole('region', { name: 'The task’s steps' })
    canvas.focus()
    await userEvent.keyboard('0++')
    await userEvent.keyboard('{ArrowRight}'.repeat(6))
  },
}

/** One-card rounds, narrower than their labels: each label is cut with an ellipsis, none overlaps. */
export const NarrowRounds: Story = {
  args: {
    rounds: [
      ASKED,
      { id: 'r2', by: 'You followed up', after: '17h later', said: 'One.' },
      { id: 'r3', by: 'You followed up', after: '17h later', said: 'Two.' },
      { id: 'r4', by: 'From the coordinator', after: '2d later', said: 'Three.' },
    ],
    steps: [
      roundStep('a', 'lead', 'r1', GraphNodeState.Done),
      roundStep('b', 'lead', 'r2', GraphNodeState.Done),
      roundStep('c', 'lead', 'r3', GraphNodeState.Done),
      roundStep('d', 'lead', 'r4', GraphNodeState.Now),
    ],
  },
  play: async ({ canvasElement }) => {
    const canvas = await within(canvasElement).findByRole('region', { name: 'The task’s steps' })
    canvas.focus()
    await userEvent.keyboard('0--')
  },
}

export const AllStates: Story = {
  render: (args) => (
    <States
      size="wide"
      cells={[
        {
          state: 'simple',
          node: (
            <div style={frame}>
              <StepGraph {...args} />
            </div>
          ),
        },
        {
          state: 'review loop',
          node: (
            <div style={frame}>
              <StepGraph {...args} steps={LOOP} />
            </div>
          ),
        },
        {
          state: 'asks you',
          node: (
            <div style={frame}>
              <StepGraph {...args} {...AsksYou.args} />
            </div>
          ),
        },
        {
          state: 'waits for an agent',
          node: (
            <div style={frame}>
              <StepGraph {...args} {...WaitsForAnAgent.args} />
            </div>
          ),
        },
        {
          state: 'stuck',
          node: (
            <div style={frame}>
              <StepGraph {...args} {...Stuck.args} />
            </div>
          ),
        },
        {
          state: 'back after merge',
          node: (
            <div style={frame}>
              <StepGraph {...args} {...BackAfterMerge.args} />
            </div>
          ),
        },
        {
          state: 'steps changed',
          node: (
            <div style={frame}>
              <StepGraph {...args} {...StepsChanged.args} />
            </div>
          ),
        },
        {
          state: 'change asks you',
          node: (
            <div style={frame}>
              <StepGraph {...args} {...ChangeAsksYou.args} />
            </div>
          ),
        },
        {
          state: 'nothing to open',
          node: (
            <div style={frame}>
              <StepGraph {...args} detail={undefined} onRound={undefined} />
            </div>
          ),
        },
      ]}
    />
  ),
  parameters: { grid: true },
}
