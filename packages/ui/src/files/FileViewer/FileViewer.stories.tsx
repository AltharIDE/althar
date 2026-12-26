import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import {
  chartBefore,
  chartNow,
  emptyReaders,
  halfwayReaders,
  printedReaders,
  slowReaders,
  troubledReaders,
  viewedReaders,
} from '../../fixtures/files/viewed'
import { FilePanel } from '../FilePanel/FilePanel'

/*
 * A file shown where the person is, in the side panel as a handed back one opens: each kind as what it is, and what it
 * says where it can't.
 */
const fileOf = (name: string) => ({ name, url: name })

const meta = {
  title: 'Files/FileViewer',
  component: FilePanel,
  parameters: { layout: 'fullscreen' },
  args: {
    path: 'reports/refund-limits.pdf',
    file: fileOf('refund-limits.pdf'),
    readers: viewedReaders,
    onOpen: fn(),
    onLink: fn(),
    onClose: fn(),
  },
  decorators: [
    (Story) => (
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 720px', height: '100vh' }}>
        <div />
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof FilePanel>
export default meta
type Story = StoryObj<typeof meta>

const dark = { globals: { theme: 'dark' } } satisfies Story

/** Pages to scroll, zoom, search and copy from. */
export const Pdf: Story = {}
export const PdfDark: Story = dark

/** Its own app was asked for, and nothing opened it. */
export const Unopened: Story = { args: { unopened: true } }

/** Finding: what it found, marked, with the steps through it. */
export const Finding: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(await c.findByRole('button', { name: 'Find' }))
    await userEvent.type(c.getByRole('textbox', { name: 'Find in this file' }), 'refund')
    await expect(await c.findByText(/^1 of \d$/)).toBeInTheDocument()
  },
}

/** Slides, with their notes. */
export const Slides: Story = { args: { path: 'plan.pptx', file: fileOf('plan.pptx') } }

/** A workbook: a tab for each sheet, and the cell the person is on. */
export const Workbook: Story = {
  args: { path: 'reports/refunds.xlsx', file: fileOf('refunds.xlsx') },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(await c.findByRole('tab', { name: 'Refunds' })).toHaveAttribute('aria-selected', 'true')
    await userEvent.click(c.getByRole('tab', { name: 'Partners' }))
    await expect(c.getByRole('tab', { name: 'Partners' })).toHaveAttribute('aria-selected', 'true')
  },
}
export const WorkbookDark: Story = { ...Workbook, ...dark }

/** A notebook as it was saved, with what each cell printed. */
export const Notebook: Story = { args: { path: 'analysis/refunds.ipynb', file: fileOf('refunds.ipynb') } }
export const NotebookDark: Story = { ...Notebook, ...dark }

/** What cells print: raw text, what went to stderr, a drawing, and words as a result. */
export const NotebookOutputs: Story = { args: { ...Notebook.args, readers: printedReaders } }
export const NotebookOutputsDark: Story = { ...NotebookOutputs, ...dark }

/** A notebook with no cell, a table with no row and a workbook with no sheet: each says so. */
export const NotebookEmpty: Story = { args: { ...Notebook.args, readers: emptyReaders } }
export const TableEmpty: Story = { args: { path: 'reports/refunds.csv', file: fileOf('refunds.csv'), readers: emptyReaders } }
export const WorkbookEmpty: Story = { args: { path: 'reports/refunds.xlsx', file: fileOf('refunds.xlsx'), readers: emptyReaders } }

/** A CSV or TSV as a table. */
export const Table: Story = { args: { path: 'reports/refunds.csv', file: fileOf('refunds.csv') } }

/** A picture a change touched: as it was, and as it is. */
export const BeforeAndAfter: Story = {
  args: { path: 'docs/refunds.svg', file: { name: 'refunds.svg', url: chartNow }, before: { name: 'refunds.svg', url: chartBefore } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await c.findByRole('img', { name: 'refunds.svg' })
    await userEvent.click(c.getByRole('radio', { name: 'Before' }))
    await waitFor(() => expect(c.getByRole('img', { name: 'refunds.svg' })).toHaveAttribute('src', chartBefore))
  },
}

/** Still opening. */
export const Opening: Story = { args: { readers: slowReaders } }

/** Still opening, how much of it is read said. */
export const OpeningLarge: Story = {
  args: { path: 'reports/refunds.xlsx', file: fileOf('refunds.xlsx'), readers: halfwayReaders },
}

/** It couldn't be opened: why, and what can be done about it. */
export const Damaged: Story = {
  args: { readers: troubledReaders('damaged') },
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement).findByRole('button', { name: 'Try again' })).toBeInTheDocument()
  },
}

/** A locked PDF asks for its password, and says where it wasn't the one. */
export const Locked: Story = { args: { readers: troubledReaders('password') } }
export const WrongPassword: Story = { args: { readers: troubledReaders('wrong-password') } }
export const WrongPasswordDark: Story = { ...WrongPassword, ...dark }
