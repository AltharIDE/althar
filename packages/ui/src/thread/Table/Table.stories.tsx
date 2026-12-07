import type { Decorator, Meta, StoryObj } from '@storybook/react-vite'
import { expect, within } from 'storybook/test'

import { refundsByDay, refundsInMonth, usageByPartner } from '../../fixtures/thread/tables'
import { threadDecorator } from '../../storybook/ThreadFrame'
import type { TableRef } from '../Shell/Shell'
import { columnsOf } from './columns'
import { Table } from './Table'
import { States, statesOn } from '../../storybook/States'

const meta = {
  title: 'Thread/Table',
  component: Table,
  decorators: [threadDecorator],
  args: {
    caption: 'Limits as they now apply',
    head: ['Endpoint', 'Budget', 'Window', 'Over the limit'],
    rows: [
      ['POST /charges', '600', '1 min', '429 · Retry-After'],
      ['POST /refunds', 'shared', '1 min', '429 · Retry-After'],
      ['GET /refunds/:id', 'none', '—', '—'],
    ],
  },
} satisfies Meta<typeof Table>
export default meta
type Story = StoryObj<typeof meta>

export const Limits: Story = {}
/** Wider than the column: it scrolls sideways. */
export const Wide: Story = {
  args: {
    head: ['Endpoint', 'Budget', 'Window', 'Over the limit', 'Header', 'Since', 'Partners affected yesterday'],
    rows: [['POST /refunds', 'shared', '1 min', '429', 'Retry-After (seconds)', '2.14', '3 of 212']],
  },
}

/** Each column sits as its values read best: numbers to the right. */
export const Aligned: Story = { args: { align: [null, 'right', 'center', 'left'] } }
/** Sentences in cells wrap, each column kept wide enough to read. */
export const Sentences: Story = {
  args: {
    caption: undefined,
    rowHeaders: false,
    wrap: true,
    head: ['Finding', 'What to do'],
    rows: [
      ['Refunds skip the partner budget when the idempotency key repeats', 'Check the key before the budget, and answer 409'],
      ['Retry-After is an HTTP date in the v1 handler', 'Leave v1 alone; refunds never go through it'],
    ],
  },
}
/** A head and no rows. */
export const Empty: Story = { args: { rows: [] } }
/** Many rows: it grows with them, and the thread scrolls. */
export const Long: Story = {
  args: {
    rows: Array.from({ length: 24 }, (_, i) => [
      `GET /refunds/${1000 + i}`,
      String(600 - i * 10),
      '1 min',
      i % 3 === 0 ? '429 · Retry-After' : '—',
    ]),
  },
}

/** A table of data, as a CSV is read: its columns laid out by its rows, and no names for its rows. */
const data = (table: TableRef, room?: { least: number; most: number }) => ({
  caption: undefined,
  rowHeaders: false,
  head: table.head,
  rows: table.rows,
  ...columnsOf(table.head, table.rows.slice(0, 100), room),
})

/* As narrow as a card in a narrow thread. */
const narrow: Decorator = (Story) => <div style={{ width: 320 }}>{Story()}</div>

/**
 * Columns of data keep the widths they are given as rows come: a longer value is cut short with …, whole on hover, and
 * numbers sit to the right, lined up by digit.
 */
export const Columns: Story = {
  args: data(refundsInMonth(8)),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('columnheader', { name: 'amount' })).toHaveStyle({ textAlign: 'right' })
    await expect(c.getAllByTitle('Duplicate charge, refunded in full after the partner asked')).not.toHaveLength(0)
  },
}
/** The same in a narrow column: the columns keep their widths, and it scrolls sideways. */
export const ColumnsNarrow: Story = { args: data(refundsInMonth(8)), decorators: [narrow] }

/** A small preview, as a card shows one: the columns share the width there is, each by its own, cut where they must. */
export const Fit: Story = {
  args: { ...data(usageByPartner, { least: 3, most: 24 }), fit: true },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getAllByRole('columnheader')).toHaveLength(14)
  },
}
/** The same in a narrow column: each column only narrower, never off the edge. */
export const FitNarrow: Story = {
  args: { ...data(refundsByDay, { least: 3, most: 24 }), fit: true },
  decorators: [narrow],
}

/* The box a filled table fills, as the side panel's body is. */
const box =
  (width: number): Decorator =>
  (Story) => <div style={{ width, height: 320, display: 'grid', boxShadow: 'inset 0 0 0 1px var(--line)' }}>{Story()}</div>

/** Filling its box, as the side panel shows one: it scrolls both ways, its head in sight. */
export const Fill: Story = { args: { ...data(refundsInMonth(40)), fill: true }, decorators: [box(640)] }
/** The same in a narrow box, wider than it: it scrolls sideways too. */
export const FillNarrow: Story = { args: { ...data(usageByPartner), fill: true }, decorators: [box(360)] }

export const AllStates: Story = {
  parameters: statesOn({ hover: '[role="region"]', focus: '[role="region"]', pressed: '[role="region"]' }),
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'with caption', node: <Table {...args} /> },
        { state: 'no caption', node: <Table {...args} caption={undefined} /> },
        { state: 'one row', node: <Table {...args} rows={args.rows.slice(0, 1)} /> },
        { state: 'aligned', node: <Table {...args} align={[null, 'right', 'center', 'left']} /> },
        { state: 'no rows', node: <Table {...args} rows={[]} /> },
        {
          state: 'sentences wrap',
          node: (
            <Table
              head={['Finding', 'What to do']}
              rows={[
                ['Refunds skip the partner budget when the idempotency key repeats', 'Check the key before the budget, and answer 409'],
              ]}
              rowHeaders={false}
              wrap
            />
          ),
        },
        { state: 'focus', node: <Table {...args} /> },
      ]}
    />
  ),
}
