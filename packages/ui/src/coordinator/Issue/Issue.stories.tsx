import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { KES_231 } from '../../fixtures/work/coordinator'
import { Brand } from '../../foundations/brands/brands'
import { IssuePriority, IssueStatus } from '../../foundations/vocabulary'
import { States, statesOn } from '../../storybook/States'
import { IssuePart, IssueRef, Issue, IssueUnread } from './Issue'
import { PriorityGlyph, StatusGlyph } from './Glyphs'

const meta = {
  title: 'Coordinator/Issue',
  component: Issue,
  args: KES_231,
  decorators: [
    (Story) => (
      <div style={{ width: 540 }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof Issue>
export default meta
type Story = StoryObj<typeof meta>

/** A Linear issue, unfurled: Linear's colour, and its field of squares on the right. */
export const Linear: Story = {}

/** Any other tracker: in ink. */
export const Jira: Story = {
  args: {
    mark: Brand.Jira,
    source: 'Jira',
    id: 'PAY-212',
    title: 'Refund webhooks retry too fast after a 429',
    href: 'https://kestrel.atlassian.net/browse/PAY-212',
    status: { state: IssueStatus.InProgress, label: 'In Progress' },
    priority: { level: IssuePriority.Medium, label: 'Medium' },
    meta: 'Payments',
    tone: 'plain',
  },
}

/** Without its page: the same card, and nothing to open. */
export const WithoutItsPage: Story = { args: { href: '' } }

/** The tracker is not connected: what went wrong, and a way to fix it. */
export const Unread: Story = {
  render: () => (
    <IssueUnread mark={Brand.Linear} source="Linear" id="KES-240" reason="Linear isn’t connected to Kestrel yet" onConnect={fn()} />
  ),
}

/** Every workflow state and priority, as drawn. */
export const Glyphs: Story = {
  render: () => (
    <div style={{ display: 'flex', gap: 14, color: 'var(--t-2)' }}>
      {Object.values(IssueStatus).map((x) => (
        <StatusGlyph key={x} status={x} />
      ))}
      {Object.values(IssuePriority).map((x) => (
        <PriorityGlyph key={x} priority={x} />
      ))}
    </div>
  ),
}

export const AllStates: Story = {
  parameters: statesOn({ hover: 'a', focus: 'a', pressed: 'a' }),
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'linear', node: <Issue {...args} /> },
        { state: 'linear, hover', force: 'hover', node: <Issue {...args} /> },
        { state: 'linear, focus', force: 'focus', node: <Issue {...args} /> },
        { state: 'plain', node: <Issue {...args} {...Jira.args} /> },
        { state: 'no status, no priority', node: <Issue {...args} status={undefined} priority={undefined} meta={undefined} /> },
        {
          state: 'long title',
          node: <Issue {...args} title="Backfill idempotency keys on every refund created before PR 1184, including partial refunds" />,
        },
        {
          state: 'unread',
          node: (
            <IssueUnread
              mark={Brand.Linear}
              source="Linear"
              id="KES-240"
              reason="Linear isn’t connected to Kestrel yet"
              onConnect={() => {}}
            />
          ),
        },
        {
          state: 'unread, no fix',
          node: <IssueUnread mark={Brand.Linear} source="Linear" id="KES-240" reason="You don’t have access to this issue" />,
        },
        { state: 'from, linear', node: <IssueRef mark={Brand.Linear} id="KES-231" linear /> },
        { state: 'from, plain', node: <IssueRef mark={Brand.Jira} id="PAY-212" /> },
        {
          state: 'from, several',
          node: (
            <IssueRef
              mark={Brand.Linear}
              id="DEV-211"
              linear
              also={[
                { mark: Brand.Linear, id: 'DEV-37', linear: true },
                { mark: Brand.GitHub, id: '#412' },
              ]}
            />
          ),
        },
      ]}
    />
  ),
}

/**
 * A task from several issues, on any trackers, heading its thread as the
 * task's screen lays them out: each with its own choice, set on its own.
 */
export const SeveralIssues: Story = {
  render: function Render(args) {
    const [parts, setParts] = useState<Readonly<Record<string, boolean>>>({ 'PAY-212': true })
    const issues = [
      args,
      { ...args, mark: Brand.Jira, source: 'Jira', id: 'PAY-212', title: 'Partners can retry refunds', tone: 'plain' as const },
    ]
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        {issues.map((issue) => (
          <IssuePart
            key={issue.id}
            id={issue.id}
            partOf={parts[issue.id] === true}
            onChange={(partOf) => setParts((all) => ({ ...all, [issue.id]: partOf }))}
          >
            <Issue {...issue} />
          </IssuePart>
        ))}
      </div>
    )
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const first = within(c.getByRole('radiogroup', { name: 'What merging does to KES-231' }))
    const second = within(c.getByRole('radiogroup', { name: 'What merging does to PAY-212' }))
    await expect(first.getByRole('radio', { name: 'Closes it' })).toHaveAttribute('aria-checked', 'true')
    await expect(second.getByRole('radio', { name: 'Part of it' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.click(first.getByRole('radio', { name: 'Part of it' }))
    await expect(first.getByRole('radio', { name: 'Part of it' })).toHaveAttribute('aria-checked', 'true')
    await expect(second.getByRole('radio', { name: 'Part of it' })).toHaveAttribute('aria-checked', 'true')
  },
}

/** Under a task's issue: the task does all of it, so its merge closes it; or only part, and its merge leaves it open. */
export const PartOfIt: Story = {
  render: function Render(args) {
    const [partOf, setPartOf] = useState(false)
    return (
      <IssuePart id={args.id} partOf={partOf} onChange={setPartOf}>
        <Issue {...args} />
      </IssuePart>
    )
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('radio', { name: 'Closes it' })).toHaveAttribute('aria-checked', 'true')
    const part = c.getByRole('radio', { name: 'Part of it' })
    await userEvent.click(part)
    await expect(part).toHaveAttribute('aria-checked', 'true')
  },
}
