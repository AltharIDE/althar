import type { Meta, StoryObj } from '@storybook/react-vite'
import { Fragment, useRef, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { STAGES, T432 } from '../../fixtures/work/coordinator'
import { CODEX, OPUS, SONNET } from '../../fixtures/world/models'
import { Brand } from '../../foundations/brands/brands'
import { TaskStatus } from '../../foundations/vocabulary'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { States, statesOn } from '../../storybook/States'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { Thread } from '../../thread/Thread/Thread'
import { TaskCard, taskCardText, TaskMark } from './TaskCard'

const meta = {
  title: 'Coordinator/TaskCard',
  component: TaskCard,
  decorators: [threadDecorator],
  args: {
    ...T432,
    status: TaskStatus.Running,
    at: 0,
    now: 'Implement · writing the backfill script',
    started: '4m ago',
    onOpen: fn(),
  },
} satisfies Meta<typeof TaskCard>
export default meta
type Story = StoryObj<typeof meta>

export const Running: Story = {
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: /Open task/ }))
    await expect(args.onOpen).toHaveBeenCalledWith('432')
  },
}

/** In Arabic: what it did reads from its right, its full stop at its left, beside where it stands. */
export const FromTheRight: Story = {
  args: { title: 'إعادة محاولة الدفع عبر checkout مرة واحدة.', now: 'تمت المهمة في README.' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByTitle('تمت المهمة في README.')).toHaveAttribute('dir', 'auto')
  },
}

/** From several issues, on any trackers: each one's mark and key in its foot. */
export const FromSeveralIssues: Story = {
  args: {
    from: { mark: Brand.Linear, id: 'DEV-211', linear: true, also: [{ mark: Brand.Linear, id: 'DEV-37', linear: true }] },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('DEV-211')).toBeVisible()
    await expect(c.getByText('DEV-37')).toBeVisible()
  },
}

/** Its lead at an effort it was set to, by the coordinator or the person: said beside its model. */
export const WithEffort: Story = {
  args: { effort: 'High' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('High')).toBeVisible()
  },
}

/** Something in it waits on you: violet, and the button answers. */
export const NeedsYou: Story = {
  args: {
    task: '431',
    status: TaskStatus.Yours,
    title: 'Refunds rate-limit like charges',
    lead: CODEX,
    from: undefined,
    started: '2h ago',
    now: 'Verify on staging · a command that reaches staging',
    steps: ['Triage', 'Implement', 'Review', 'Security review', 'Verify', 'Draft PR'],
    at: 4,
  },
}

/** The app's word for a ready change with something in its way, which its card says in place of Needs you. */
const NOT_READY = 'Not ready to accept'

/**
 * Its failing checks brought to you by its lead, as nothing the change can fix: violet, it waits on you, in the board's word,
 * with its lead's line. Nothing asks a question, so the button opens it rather than answering.
 */
export const ChecksHandedBack: Story = {
  args: {
    task: '433',
    status: TaskStatus.Yours,
    asks: false,
    title: 'Fix the remaining disclosure eval fails',
    lead: OPUS,
    effort: 'High',
    from: undefined,
    started: '5h ago',
    now: 'OpenRouter is out of credit: both evals get 402 Payment Required, even with one eval running alone',
    pr: 'MR !89',
    steps: ['Implement', 'Review'],
    at: 1,
    text: { status: { ...taskCardText.status, [TaskStatus.Yours]: NOT_READY } },
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText(NOT_READY)).toBeVisible()
    await expect(c.queryByRole('button', { name: /Answer/ })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: /Open task/ }))
    await expect(args.onOpen).toHaveBeenCalledWith('433')
  },
}

export const Done: Story = {
  args: {
    task: '429',
    status: TaskStatus.Done,
    title: 'Webhook retries respect partner limits',
    lead: SONNET,
    from: undefined,
    started: 'took 48m',
    now: 'Draft PR opened; checks passed',
    pr: 'Draft PR 1187',
    steps: ['Implement', 'Review', 'Draft PR'],
    at: 3,
  },
}

/** Paused for a usage limit: nothing moves, and it resumes on its own. Not violet: it does not wait on you. */
export const Paused: Story = {
  args: {
    task: '433',
    status: TaskStatus.Paused,
    title: 'Find why the nightly partner export got slow',
    lead: CODEX,
    from: undefined,
    started: '40m ago',
    now: 'Security review waits for Claude Code · resets 14:00',
    steps: ['Implement', 'Review', 'Security review', 'Draft PR'],
    at: 2,
  },
}

/** Its step waits for the connection, the computer offline: Paused, and it carries on by itself once it is back. */
export const WaitingForTheConnection: Story = {
  args: { status: TaskStatus.Paused, now: 'Waiting for the connection', started: '12m ago' },
}

/** Stopped by another task's lead: who, and the reason it gave, under the title, as much as two lines, whole on hover. */
export const StoppedByALead: Story = {
  args: {
    task: '431',
    status: TaskStatus.Stopped,
    title: 'Mobile: thread list loses its place after a reconnect',
    lead: OPUS,
    from: undefined,
    started: 'ran 12m',
    why: 'Stopped by Phone pairs with this Mac over Wi-Fi: its reconnect code is being rewritten there first',
    steps: ['Implement', 'Review'],
    at: 0,
  },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByTitle(/^Stopped by Phone pairs with this Mac over Wi-Fi: its reconnect/)).toBeInTheDocument()
  },
}

/** Stopped by you: it keeps its branch and record. */
export const Stopped: Story = {
  args: {
    task: '428',
    status: TaskStatus.Stopped,
    title: 'Move partner webhooks to the new queue',
    lead: OPUS,
    from: undefined,
    started: 'ran 22m',
    now: 'during Implement · the branch is kept',
    steps: ['Implement', 'Review', 'Draft PR'],
    at: 0,
  },
}

/** Each status change posts a new card; the one before folds into a mark where it was. The latest mark says where the task is now. */
function OverTime() {
  const [stage, setStage] = useState(4)
  const card = useRef<HTMLDivElement>(null)
  const [found, setFound] = useState(0)
  const live = STAGES[stage] ?? STAGES[0]
  return (
    <Thread label="Task 432">
      {STAGES.slice(0, stage).map((st, i) => (
        <Fragment key={i}>
          <TaskMark
            task={T432.task}
            verb={st.verb}
            detail={st.detail}
            at={st.at}
            steps={T432.steps}
            step={st.step}
            seen={'seen' in st ? st.seen : undefined}
            now={live.label}
            last={i === stage - 1}
            onJump={() => {
              card.current?.scrollIntoView({ block: 'center' })
              setFound(found + 1)
            }}
          />
        </Fragment>
      ))}
      <TaskCard
        key={`${stage}-${found}`}
        ref={card}
        {...T432}
        fresh={stage > 0 && found === 0}
        found={found > 0}
        status={live.status}
        at={live.step}
        seen={'seen' in live ? live.seen : undefined}
        now={live.now}
        started={live.started}
        pr={'pr' in live ? live.pr : undefined}
        onOpen={() => {}}
      />
      <div style={{ display: 'flex', gap: 14 }}>
        <LinkButton disabled={stage === STAGES.length - 1} onClick={() => setStage(stage + 1)}>
          Next status change
        </LinkButton>
        <LinkButton disabled={stage === 0} onClick={() => setStage(0)}>
          Back to the start
        </LinkButton>
      </div>
    </Thread>
  )
}

/** Every status at the narrowest and widest the chat gives it, with an issue, a pull request and a question: text gives way, the button never. */
export const Widths: Story = {
  parameters: { layout: 'padded' },
  decorators: [],
  render: (args) => {
    const cards = [
      { ...args, ...Done.args, from: T432.from },
      { ...args, ...NeedsYou.args, from: T432.from, pr: 'Draft PR 1187, after Draft PR 1102 and PR 1090' },
      { ...args, ...Paused.args },
      { ...args, status: TaskStatus.Queued, now: 'Waiting for a free agent · 2 are busy', started: '1m ago' },
      { ...args, ...Stopped.args },
      { ...args, effort: 'High', pr: 'Draft PR 1187' },
      { ...args, question: true, steps: [], title: 'Why do refunds fail fast?', effort: 'High', now: undefined },
    ]
    return (
      <div style={{ display: 'flex', gap: 32, alignItems: 'flex-start' }}>
        {[320, 720].map((w) => (
          <div key={w} style={{ width: w, display: 'flex', flexDirection: 'column', gap: 14 }}>
            {cards.map((card, i) => (
              <TaskCard key={i} {...card} />
            ))}
          </div>
        ))}
      </div>
    )
  },
}

/** The fullest foot (lead and effort, issue, pull request) from the narrowest chat to the widest: one row at each, the lead giving way first. */
export const FootAtWidths: Story = {
  parameters: { layout: 'padded' },
  decorators: [],
  render: (args) => (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
      {[320, 360, 420, 480, 560, 720].map((w) => (
        <div key={w} style={{ width: w }}>
          <TaskCard {...args} effort="High" from={T432.from} pr="Draft PR 1187" />
        </div>
      ))}
    </div>
  ),
}

/** The foot at its worst: a long issue key and a long model name, with and without a pull request, at the narrowest chat. It clips inside the card and never reaches the button. */
export const LongFacts: Story = {
  parameters: { layout: 'padded' },
  decorators: [],
  render: (args) => {
    const from = { ...T432.from, id: 'TEAMPROJECT-123456' }
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 14, width: 320 }}>
        <TaskCard {...args} lead={SONNET} effort="High" from={from} />
        <TaskCard {...args} lead={SONNET} effort="High" from={from} pr="Draft PR 1187" />
        <TaskCard {...args} {...NeedsYou.args} lead={SONNET} from={from} pr="Draft PR 1187" />
      </div>
    )
  },
}

export const TaskOverTime: Story = { render: () => <OverTime /> }

export const AllStates: Story = {
  parameters: statesOn({ hover: 'button:first-of-type', focus: 'button:first-of-type', pressed: 'button:first-of-type' }),
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'running', node: <TaskCard {...args} /> },
        { state: 'needs you', node: <TaskCard {...args} {...NeedsYou.args} /> },
        { state: 'done', node: <TaskCard {...args} {...Done.args} /> },
        { state: 'paused', node: <TaskCard {...args} {...Paused.args} /> },
        { state: 'stopped', node: <TaskCard {...args} {...Stopped.args} /> },
        { state: 'sent back a step', node: <TaskCard {...args} at={0} seen={2} now="Implement · round 2" /> },
        { state: 'a question', node: <TaskCard {...args} question steps={[]} title="Why do refunds fail fast?" /> },
        { state: 'no way in', node: <TaskCard {...args} onOpen={undefined} /> },
        { state: 'open, hover', force: 'hover', node: <TaskCard {...args} /> },
        { state: 'open, focus', force: 'focus', node: <TaskCard {...args} /> },
        {
          state: 'mark, latest',
          node: (
            <TaskMark
              task="432"
              verb="moved to Review"
              detail="dry run clean on 18,402 refunds"
              at="11:44"
              steps={T432.steps}
              step={2}
              now="Review"
              last
              onJump={() => {}}
            />
          ),
        },
        {
          state: 'mark, older',
          node: (
            <TaskMark
              task="432"
              verb="started"
              detail="Opus 5 leads"
              at="11:02"
              steps={T432.steps}
              step={0}
              now="Review"
              onJump={() => {}}
            />
          ),
        },
        {
          state: 'mark, sent back',
          node: <TaskMark task="432" verb="went back to Implement" at="11:50" steps={T432.steps} step={0} seen={2} now="Implement" last />,
        },
      ]}
    />
  ),
}

export const ErrandWaiting: Story = { args: { errands: ['Merges once checks pass'] } }

/** Gone to from elsewhere: lit a moment, so it is found. */
export const Found: Story = { args: { found: true } }
