import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { refundsByDay, refundsInMonth, usageByPartner } from '../../fixtures/thread/tables'
import { refDoc } from '../../fixtures/world/kestrel'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { ThreadShellProvider } from '../Shell/Shell'
import { FileArtifact } from './FileArtifact'
import { States, statesOn } from '../../storybook/States'

const meta = {
  title: 'Thread/FileArtifact',
  component: FileArtifact,
  decorators: [threadDecorator],
  args: { path: 'docs/api/refunds-rate-limits.md', kind: 'Markdown', size: '2.1 KB', lines: 64, body: refDoc.body, onOpen: fn() },
} satisfies Meta<typeof FileArtifact>
export default meta
type Story = StoryObj<typeof meta>

/** Its preview opens the file in the side panel. */
export const Written: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Read in the panel' }))
    await expect(c.getByRole('complementary', { name: 'refunds-rate-limits.md' })).toBeInTheDocument()
  },
}

/** Its contents are still being read. */
export const Loading: Story = { args: { body: undefined, lines: undefined, size: undefined, loading: true } }

/** Its contents couldn't be read: the file went, or is too large to show. */
export const ReadFailed: Story = {
  args: { body: undefined, lines: undefined, error: 'This file isn’t in the task’s worktree any more.' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText(/isn’t in the task’s worktree/)).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Read in the panel' })).not.toBeInTheDocument()
    await expect(c.queryByRole('button', { name: /Copy/ })).not.toBeInTheDocument()
  },
}

/** A file with nothing in it. */
export const Empty: Story = { args: { body: '', lines: 0, size: '0 B' } }

/** Not a document: what it is and where, and a way into the editor; no preview. */
export const NotADocument: Story = {
  args: { path: 'exports/refunds-2026-10.json', kind: 'JSON', size: '48 KB', lines: 1204, body: undefined },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('refunds-2026-10.json')).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Read in the panel' })).not.toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Open in editor' })).toBeInTheDocument()
  },
}

/** Only what the agent knows of it: its name and kind. */
export const NameAlone: Story = {
  args: { path: 'notes.pdf', kind: 'PDF', size: undefined, lines: undefined, body: undefined, onOpen: undefined },
}

/** A long document: the preview shows its start and fades. */
export const Long: Story = { args: { body: Array.from({ length: 12 }, () => refDoc.body).join('\n\n'), lines: 768, size: '25 KB' } }

/** A CSV: its first rows as a small table, numbers to the right; it opens in the side panel as a table. */
export const ATable: Story = {
  args: { path: 'reports/refunds-by-day.csv', kind: 'CSV', size: '212 B', lines: undefined, body: undefined, table: refundsByDay },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('columnheader', { name: 'amount' })).toHaveStyle({ textAlign: 'right' })
    // Whole on its card: nothing more to say of it.
    await expect(c.queryByText(/more row/)).not.toBeInTheDocument()
    await expect(c.queryByRole('button', { name: /Copy/ })).not.toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Read in the panel' }))
    const panel = within(c.getByRole('complementary', { name: 'refunds-by-day.csv' }))
    await expect(panel.getByRole('radio', { name: 'Table' })).toBeChecked()
    await expect(panel.getByText('4 rows')).toBeInTheDocument()
  },
}

/** Wider than its card: its first six columns, and how many more there are. */
export const AWideTable: Story = {
  args: { path: 'reports/usage-by-partner.csv', kind: 'CSV', size: '1 KB', lines: undefined, body: undefined, table: usageByPartner },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getAllByRole('columnheader')).toHaveLength(6)
    await expect(c.getByText('1 more row · 8 more columns')).toBeInTheDocument()
  },
}

/** Longer than its card: its first five rows, and how many more there are. */
export const ALongTable: Story = {
  args: { path: 'exports/refunds-2026-11.csv', kind: 'CSV', size: '1.2 MB', lines: undefined, body: undefined, table: refundsInMonth() },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getAllByRole('row')).toHaveLength(6)
    await expect(c.getByText('12,475 more rows')).toBeInTheDocument()
  },
}

/** Its rows still being counted: their line keeps its place, so nothing moves as the count comes. */
export const ATableCounting: Story = {
  args: {
    path: 'exports/refunds-2026-11.csv',
    kind: 'CSV',
    size: '1.2 MB',
    lines: undefined,
    body: undefined,
    table: { ...refundsInMonth(), total: undefined },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByText(/more row/)).not.toBeInTheDocument()
  },
}

/** It doesn't read as a table: said plainly; it opens all the same, to its source. */
export const ATableThatDoesntRead: Story = {
  args: {
    path: 'exports/refunds-2026-11.csv',
    kind: 'CSV',
    size: '1.2 MB',
    lines: undefined,
    body: undefined,
    table: { head: [], rows: [] },
    error: 'This file stops reading as a table at line 1,204.',
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('This file stops reading as a table at line 1,204.')).toBeInTheDocument()
    await expect(c.queryByRole('table')).not.toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Read in the panel' })).toBeInTheDocument()
  },
}

/** A CSV with nothing in it. */
export const AnEmptyTable: Story = {
  args: { path: 'exports/none.csv', kind: 'CSV', size: '0 B', lines: undefined, body: undefined, table: { head: [], rows: [], total: 0 } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Empty file')).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Read in the panel' })).not.toBeInTheDocument()
  },
}

export const AllStates: Story = {
  parameters: statesOn({ hover: '[class*="preview"]', focus: '[class*="more"]', pressed: '[class*="more"]' }),
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'written', node: <FileArtifact {...args} /> },
        { state: 'no editor', node: <FileArtifact {...args} onOpen={undefined} /> },
        {
          state: 'no side panel in the shell',
          node: (
            <ThreadShellProvider value={{}}>
              <FileArtifact {...args} />
            </ThreadShellProvider>
          ),
        },
        { state: 'loading', node: <FileArtifact {...args} body={undefined} loading /> },
        {
          state: 'read failed',
          node: <FileArtifact {...args} body={undefined} error="This file isn’t in the task’s worktree any more." />,
        },
        { state: 'empty', node: <FileArtifact {...args} body="" lines={0} size="0 B" /> },
        {
          state: 'not a document',
          node: <FileArtifact {...args} path="exports/refunds-2026-10.json" kind="JSON" size="48 KB" lines={1204} body={undefined} />,
        },
        {
          state: 'a table',
          node: (
            <FileArtifact
              {...args}
              path="reports/refunds-by-day.csv"
              kind="CSV"
              size="212 B"
              lines={undefined}
              body={undefined}
              table={refundsByDay}
            />
          ),
        },
        {
          state: 'a wide table',
          node: (
            <FileArtifact
              {...args}
              path="reports/usage-by-partner.csv"
              kind="CSV"
              size="1 KB"
              lines={undefined}
              body={undefined}
              table={usageByPartner}
            />
          ),
        },
        {
          state: 'a long table',
          node: (
            <FileArtifact
              {...args}
              path="exports/refunds-2026-11.csv"
              kind="CSV"
              size="1.2 MB"
              lines={undefined}
              body={undefined}
              table={refundsInMonth(5)}
            />
          ),
        },
        {
          state: 'a table, counting',
          node: (
            <FileArtifact
              {...args}
              path="exports/refunds-2026-11.csv"
              kind="CSV"
              size="1.2 MB"
              lines={undefined}
              body={undefined}
              table={{ ...refundsInMonth(5), total: undefined }}
            />
          ),
        },
        {
          state: 'a table that doesn’t read',
          node: (
            <FileArtifact
              {...args}
              path="exports/refunds-2026-11.csv"
              kind="CSV"
              size="1.2 MB"
              lines={undefined}
              body={undefined}
              table={{ head: [], rows: [] }}
              error="This file stops reading as a table at line 1,204."
            />
          ),
        },
        { state: 'hover', node: <FileArtifact {...args} /> },
        { state: 'focus', node: <FileArtifact {...args} /> },
        { state: 'pressed', node: <FileArtifact {...args} /> },
      ]}
    />
  ),
}
