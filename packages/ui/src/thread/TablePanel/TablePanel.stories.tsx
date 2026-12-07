import { useState, type ReactNode } from 'react'
import type { Decorator, Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { refundsByDay, refundsInMonth, usageByPartner } from '../../fixtures/thread/tables'
import type { TableRef } from '../Shell/Shell'
import type { CodeRead } from '../Code/code'
import { TablePanel, type TablePanelProps } from './TablePanel'
import { States, statesOn } from '../../storybook/States'

/** A table's rows as a CSV writes them, for its source. */
const csvOf = (table: TableRef): CodeRead => {
  const lines = [table.head, ...table.rows].map((row) =>
    row.map((cell) => (/[",\n]/.test(cell) ? `"${cell.replaceAll('"', '""')}"` : cell)).join(','),
  )
  return { text: lines.join('\n'), from: 1, total: (table.total ?? table.rows.length) + 1, cut: false }
}

const meta = {
  title: 'Thread/TablePanel',
  component: TablePanel,
  parameters: { layout: 'fullscreen' },
  args: { path: 'reports/refunds-by-day.csv', table: refundsByDay, source: csvOf(refundsByDay), onClose: fn(), onOpen: fn() },
} satisfies Meta<typeof TablePanel>
export default meta
type Story = StoryObj<typeof meta>

/* Where the panel lives: a column beside the thread, 520 pixels wide, or as narrow as it goes. */
const besideAt =
  (width: number): Decorator =>
  (Story) => (
    <div style={{ display: 'grid', gridTemplateColumns: `1fr ${width}px`, height: '100vh' }}>
      <div />
      <Story />
    </div>
  )
const beside = besideAt(520)

/** A small file, whole: its head, its rows, numbers to the right, and how many rows it has. */
export const Small: Story = {
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('columnheader', { name: 'amount' })).toHaveStyle({ textAlign: 'right' })
    await expect(c.getByRole('columnheader', { name: 'partner' })).not.toHaveStyle({ textAlign: 'right' })
    await expect(c.getByRole('cell', { name: 'Globex, Ltd.' })).toBeInTheDocument()
    await expect(c.getByText('4 rows')).toBeInTheDocument()
  },
}

/** Wider than the panel: its columns keep their widths, and it scrolls sideways. */
export const Wide: Story = {
  args: { path: 'reports/usage-by-partner.csv', table: usageByPartner, source: csvOf(usageByPartner) },
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getAllByRole('columnheader')).toHaveLength(14)
    await expect(c.getByText('6 rows')).toBeInTheDocument()
  },
}

/** A long one, the page a time as the person nears the end of what is read. */
function Paged(props: TablePanelProps & { read: number; total: number }) {
  const { read: first, total, ...rest } = props
  const [read, setRead] = useState(first)
  const more = read < total
  return <TablePanel {...rest} table={refundsInMonth(read, total)} more={more} onMore={() => setRead((at) => Math.min(total, at + 200))} />
}

export const Long: Story = {
  args: { path: 'exports/refunds-2026-11.csv', table: refundsInMonth(), source: csvOf(refundsInMonth(60)) },
  decorators: [beside],
  render: (args) => <Paged {...args} read={200} total={12_480} />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('12,480 rows')).toBeInTheDocument()
    await expect(c.getByRole('cell', { name: 're_100000' })).toBeInTheDocument()
    // Reading on as it goes, it says nothing of what it holds.
    await expect(c.queryByText(/The first/)).not.toBeInTheDocument()
  },
}

/** Read as far as the panel holds: a quiet line says how many of all of them show. */
export const Held: Story = {
  args: { path: 'exports/refunds-2026-11.csv', table: refundsInMonth(400, 12_480), more: false },
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('The first 400 of 12,480 rows show here.')).toBeInTheDocument()
  },
}

/** Its source, as written: View source in the switch, or m. */
export const Source: Story = {
  args: { defaultWay: 'source' },
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText(/2026-11-02,14/)).toBeInTheDocument()
    await expect(c.getByRole('button', { name: /Copy/ })).toBeInTheDocument()
  },
}

/** Back from its source to the table, by the switch: Copy goes with the source. */
export const BackToTable: Story = {
  args: { defaultWay: 'source' },
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('radio', { name: 'Table' }))
    await expect(c.getByRole('columnheader', { name: 'day' })).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: /Copy/ })).not.toBeInTheDocument()
  },
}

/** As narrow as the panel goes, a long name: its path gives way first, then its count, whole, and its name is cut last. */
export const Narrow: Story = {
  args: {
    path: 'exports/partners/refunds-2026-11-by-partner-and-day.csv',
    table: refundsInMonth(),
    more: true,
    source: csvOf(refundsInMonth(60)),
  },
  decorators: [besideAt(360)],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('12,480 rows')).toBeInTheDocument()
  },
}

/** The key between them: m, from anywhere in the panel. */
export const ByKey: Story = {
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    c.getByRole('button', { name: 'Open in editor' }).focus()
    await userEvent.keyboard('m')
    await expect(c.getByText(/2026-11-02,14/)).toBeInTheDocument()
    await userEvent.keyboard('m')
    await expect(c.getByRole('columnheader', { name: 'day' })).toBeInTheDocument()
  },
}

const brokenSource: CodeRead = {
  text: 'day,refunds,amount\n2026-11-02,14,1204.50\n2026-11-03,9,"880.00\n2026-11-04,21,2310.75\n',
  from: 1,
  total: 5,
  cut: false,
}

/** It doesn't read as a table: said plainly, over its source; no switch. */
export const Broken: Story = {
  args: { table: undefined, source: brokenSource, error: 'This file stops reading as a table at line 3.' },
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('This file stops reading as a table at line 3.')).toBeInTheDocument()
    await expect(c.getByText(/"880.00/)).toBeInTheDocument()
    await expect(c.queryByRole('radiogroup')).not.toBeInTheDocument()
  },
}

/** Too large to read as a table: said, over the start of its source. */
export const TooLarge: Story = {
  args: {
    path: 'exports/events-2026.csv',
    table: undefined,
    source: { ...csvOf(refundsInMonth(400)), total: 412_904, cut: true },
    error: 'This file is too large to show as a table. Open it in your editor.',
  },
  decorators: [beside],
}

/** Still being read. */
export const Loading: Story = { args: { table: undefined, source: undefined }, decorators: [beside] }

/** Nothing in it. */
export const Empty: Story = {
  args: { path: 'exports/none.csv', table: { head: [], rows: [], total: 0 }, source: { text: '', from: 1, total: 0, cut: false } },
  decorators: [beside],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Nothing in this file.')).toBeInTheDocument()
  },
}

/** A head and no rows under it. */
export const HeadAlone: Story = {
  args: { path: 'exports/none.csv', table: { head: ['id', 'charge', 'amount'], rows: [], total: 0 } },
  decorators: [beside],
}

/* The panel is a column beside the thread; its states side by side, the header actions forced. */
export const AllStates: Story = {
  parameters: {
    ...statesOn({ hover: 'button:first-of-type', focus: 'button:last-child', pressed: 'button:first-of-type' }),
    layout: 'padded',
  },
  render: (args) => (
    <States
      size="thread"
      cells={[
        {
          state: 'small',
          node: (
            <Box>
              <TablePanel {...args} />
            </Box>
          ),
        },
        {
          state: 'wide',
          node: (
            <Box>
              <TablePanel {...args} path="reports/usage-by-partner.csv" table={usageByPartner} />
            </Box>
          ),
        },
        {
          state: 'long, reading on',
          node: (
            <Box>
              <TablePanel {...args} path="exports/refunds-2026-11.csv" table={refundsInMonth(40)} more />
            </Box>
          ),
        },
        {
          state: 'held',
          node: (
            <Box>
              <TablePanel {...args} path="exports/refunds-2026-11.csv" table={refundsInMonth(40)} />
            </Box>
          ),
        },
        {
          state: 'counting',
          node: (
            <Box>
              <TablePanel {...args} path="exports/refunds-2026-11.csv" table={{ ...refundsInMonth(40), total: undefined }} more />
            </Box>
          ),
        },
        {
          state: 'source',
          node: (
            <Box>
              <TablePanel {...args} way="source" />
            </Box>
          ),
        },
        {
          state: 'broken',
          node: (
            <Box>
              <TablePanel {...args} table={undefined} source={brokenSource} error="This file stops reading as a table at line 3." />
            </Box>
          ),
        },
        {
          state: 'no editor',
          node: (
            <Box>
              <TablePanel {...args} onOpen={undefined} />
            </Box>
          ),
        },
        {
          state: 'loading',
          node: (
            <Box>
              <TablePanel {...args} table={undefined} />
            </Box>
          ),
        },
        {
          state: 'empty',
          node: (
            <Box>
              <TablePanel {...args} table={{ head: [], rows: [], total: 0 }} />
            </Box>
          ),
        },
        {
          state: 'hover',
          node: (
            <Box>
              <TablePanel {...args} />
            </Box>
          ),
        },
        {
          state: 'focus',
          node: (
            <Box>
              <TablePanel {...args} />
            </Box>
          ),
        },
        {
          state: 'pressed',
          node: (
            <Box>
              <TablePanel {...args} />
            </Box>
          ),
        },
      ]}
    />
  ),
}

function Box({ children }: { children: ReactNode }) {
  return <div style={{ height: 360, display: 'grid' }}>{children}</div>
}
