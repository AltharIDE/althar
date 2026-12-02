import type { Meta, StoryObj } from '@storybook/react-vite'

import { PROJECT } from '../../fixtures/world/meridian'
import { CODEX, GEMINI_PRO, OPUS } from '../../fixtures/world/models'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { Prose, Turn } from '../Turn/Turn'
import { expect, fn, userEvent, within } from 'storybook/test'

import { Compacted, Interrupted, JumpToLatest, LeadLine, LimitMoved, ModelSwap, Restarted, ThreadDivider, ThreadEmpty } from './Furniture'
import { States, statesOn } from '../../storybook/States'

const meta = {
  title: 'Thread/Furniture',
  component: ThreadDivider,
  decorators: [threadDecorator],
  args: { icon: 'compress', children: 'Earlier turns summarised · 212k → 38k tokens', action: 'Show summary', onAction: fn() },
} satisfies Meta<typeof ThreadDivider>
export default meta
type Story = StoryObj<typeof meta>

export const ContextCompacted: Story = {}
/** As the agent reports a compaction itself: its line, and the summary it kept, opened. */
export const ContextCompactedSummary: Story = {
  render: () => (
    <Compacted
      defaultOpen
      summary={
        <p style={{ margin: 0 }}>
          We were fixing the checkout retry: a 429 now waits out its Retry-After, in seconds or as a date, and retries once.
        </p>
      }
    >
      Context compacted · 212k → 38k tokens
    </Compacted>
  ),
}
/** A task's folder whose link to its repository broke, as after moving to another build with the same profile, repaired by Althar (decisions: workspaces-and-runs, A worktree whose link broke). */
export const FolderRepaired: Story = {
  args: { icon: 'folder', children: 'Folder link repaired, and its review copy’s', action: undefined, onAction: undefined },
}
/** You interrupted a turn with the composer's square; the task kept going. */
export const InterruptedByYou: Story = {
  render: () => (
    <Turn model={CODEX} at="20m ago">
      <Prose>
        Replaying the staging log now. The first 1,200 refunds match charges exactly; I am going to widen it to the full day and
      </Prose>
      <Interrupted />
    </Turn>
  ),
}
/** Althar restarted mid-task: it checks what already happened before carrying on. */
export const RestartedChecking: Story = { render: () => <Restarted checking /> }
/** Checked, and carried on. */
export const RestartedCarriedOn: Story = { render: () => <Restarted /> }
/** A usage limit the rule handled: the work moved. */
export const LimitHandled: Story = {
  render: () => <LimitMoved what="Security review" to={GEMINI_PRO} runtime="Claude Code" resets="14:00" project={PROJECT} />,
}
/** No other agent free: it waits. */
export const LimitWaits: Story = { render: () => <LimitMoved what="The lead" runtime="Claude Code" resets="14:00" project={PROJECT} /> }
export const EmptyThread: Story = {
  render: () => (
    <ThreadEmpty kicker="Task 432 · held before it started" title="Backfill idempotency keys on refunds created before PR 1184">
      Nothing has run yet.
    </ThreadEmpty>
  ),
}

/** The lead changed mid-thread. */
export const LeadChanged: Story = {
  render: () => <ModelSwap to={CODEX} note="picks up from the task’s record, not from Opus 5’s memory" />,
}

/** Who leads, once the task has started. A long reason is cut short; all of it is in the title. */
export const Lead: Story = {
  render: () => <LeadLine model={OPUS} why="src/refunds is money handling; led 8 tasks here, 7 merged after one review round" />,
}

const onJump = fn()

/** New below where you scrolled up to. */
export const NewBelow: Story = {
  render: () => <JumpToLatest count={3} onJump={onJump} />,
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: /^3 new/ }))
    await expect(onJump).toHaveBeenCalled()
  },
}

export const AllStates: Story = {
  parameters: statesOn({ hover: 'button:first-of-type', focus: 'button:first-of-type', pressed: 'button:first-of-type' }),
  render: (args) => (
    <States
      size="thread"
      cells={[
        {
          state: 'divider',
          node: (
            <ThreadDivider icon={args.icon} action="Show summary" onAction={() => {}}>
              {args.children}
            </ThreadDivider>
          ),
        },
        { state: 'divider, no action', node: <ThreadDivider icon={args.icon}>{args.children}</ThreadDivider> },
        {
          state: 'action, hover',
          force: 'hover',
          node: (
            <ThreadDivider icon={args.icon} action="Show summary" onAction={() => {}}>
              {args.children}
            </ThreadDivider>
          ),
        },
        {
          state: 'action, focus',
          force: 'focus',
          node: (
            <ThreadDivider icon={args.icon} action="Show summary" onAction={() => {}}>
              {args.children}
            </ThreadDivider>
          ),
        },
        { state: 'interrupted by you', node: <Interrupted /> },
        { state: 'restarted, checking', node: <Restarted checking /> },
        { state: 'restarted, carried on', node: <Restarted /> },
        {
          state: 'limit, moved',
          node: <LimitMoved what="Security review" to={GEMINI_PRO} runtime="Claude Code" resets="14:00" project={PROJECT} />,
        },
        { state: 'limit, waits', node: <LimitMoved what="The lead" runtime="Claude Code" resets="14:00" project={PROJECT} /> },
        { state: 'empty thread', node: <ThreadEmpty kicker="Task 432" title="Backfill idempotency keys" /> },
        { state: 'lead changed', node: <ModelSwap to={CODEX} note="picks up from the task’s record" /> },
        { state: 'lead changed, no note', node: <ModelSwap to={CODEX} /> },
        { state: 'lead', node: <LeadLine model={OPUS} why="money path across 3 files" /> },
        {
          state: 'lead, long reason',
          node: (
            <LeadLine
              model={OPUS}
              why="src/refunds is money handling; led 8 tasks here, 7 merged after one review round, and 60% of the week left"
            />
          ),
        },
        { state: 'new below', node: <JumpToLatest count={3} onJump={() => {}} /> },
        { state: 'scrolled up, nothing counted', node: <JumpToLatest onJump={() => {}} /> },
        { state: 'new below, hover', force: 'hover', node: <JumpToLatest count={12} onJump={() => {}} /> },
      ]}
    />
  ),
}
export const FolderRepairedDark: Story = { ...FolderRepaired, globals: { theme: 'dark' } }

const RAW_ANSWER = JSON.stringify(
  {
    status: 200,
    body: {
      html_url: 'https://github.com/AltharIDE/althar/pull/698',
      body: 'The note an errand step leaves was the person’s whole message and the host’s whole answer. '.repeat(10),
      user: { login: 'ninemate', url: 'https://api.github.com/users/ninemate' },
    },
  },
  null,
  2,
)

/** A coordinator thread's note of an errand step: one wrapping line, its raw answer folded under Details. */
export const LongNoteWithDetails: Story = {
  args: {
    icon: 'agents',
    action: undefined,
    onAction: undefined,
    details: RAW_ANSWER,
    children: (
      <>
        Asked balazsotakomaiya to review <a href="https://github.com/AltharIDE/althar/pull/698">#698</a>
      </>
    ),
  },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Details' }))
    await expect(await within(canvasElement).findByText(/"status": 200/)).toBeVisible()
  },
}
