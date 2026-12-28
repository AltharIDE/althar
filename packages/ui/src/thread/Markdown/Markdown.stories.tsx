import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, userEvent, waitFor, within } from 'storybook/test'

import { broken, diagramMessage, flowchart, sequence, wide } from '../../fixtures/thread/diagrams'
import { refDoc } from '../../fixtures/world/kestrel'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { Markdown } from './Markdown'
import { States } from '../../storybook/States'

const meta = { title: 'Thread/Markdown', component: Markdown, decorators: [threadDecorator], args: { source: refDoc.body } } satisfies Meta<
  typeof Markdown
>
export default meta

const RICH = `- [x] Wrap the refund route
- [ ] Update the API reference

| Route | Limit |
| :-- | --: |
| charges | 600/min |
| refunds | shared |

See [the spec](https://docs.example.com/rate-limits) and ~~the old note~~.`

/* Tables as agents write them in a message. */
const LIMITS = `Limits as they now apply:

| Endpoint | Budget | Window | Over the limit |
| :-- | --: | :-: | :-- |
| \`POST /charges\` | 600 | 1 min | 429 · Retry-After |
| \`POST /refunds\` | shared | 1 min | 429 · Retry-After |
| \`GET /refunds/:id\` | none | — | — |`

/* Half written: the head and two rows so far, then the head alone, before its rule arrives. */
const STREAMING = LIMITS.split('\n').slice(0, 6).join('\n')
const HEAD_ONLY = LIMITS.split('\n').slice(0, 3).join('\n')

const SENTENCES = `| Finding | Where | What to do |
| --- | --- | --- |
${Array.from(
  { length: 14 },
  (_, i) =>
    `| Refund ${i + 1} skips the partner budget when the idempotency key repeats within the window | \`src/refunds/router.ts:${18 + i}\` | Check the key before the budget, and answer 409 rather than spending it twice |`,
).join('\n')}`

const NO_ROWS = `| Endpoint | Budget |
| --- | --- |`

const UNSAFE = `A [link that runs script](javascript:alert(1)) stays text. <b onclick="x">So does this</b>.`
type Story = StoryObj<typeof meta>

export const InTheThread: Story = {}
/** A size up, in the side panel. */
export const InThePanel: Story = { args: { size: 'panel' } }

/** A table in a message: the kit's, sitting each column as the markdown says. */
export const ATable: Story = {
  args: { source: LIMITS },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('columnheader', { name: 'Budget' })).toHaveStyle({ textAlign: 'right' })
    await expect(c.getByRole('cell', { name: 'shared' })).toBeInTheDocument()
    await expect(c.getByRole('region')).toHaveAttribute('tabindex', '0')
  },
}
/** While the message streams: the rows so far; before the head's rule arrives, the head is a line of text. */
export const TableWhileStreaming: Story = {
  render: () => (
    <>
      <Markdown source={STREAMING} />
      <Markdown source={HEAD_ONLY} />
    </>
  ),
}
/** Long, with sentences in its cells: they wrap, and the rest scrolls. */
export const LongTable: Story = { args: { source: SENTENCES } }
/** A head and no rows. */
export const EmptyTable: Story = { args: { source: NO_ROWS } }

export const AllStates: Story = {
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'thread', node: <Markdown {...args} /> },
        { state: 'panel', node: <Markdown {...args} size="panel" /> },
        { state: 'a preview: the first three blocks', node: <Markdown {...args} to={3} /> },
        { state: 'task list, table, link', node: <Markdown source={RICH} /> },
        { state: 'unsafe link and raw HTML, shown as text', node: <Markdown source={UNSAFE} /> },
        { state: 'a table', node: <Markdown source={LIMITS} /> },
        { state: 'a table, streaming', node: <Markdown source={STREAMING} /> },
        { state: 'a table, head before its rule', node: <Markdown source={HEAD_ONLY} /> },
        { state: 'a table, long sentences', node: <Markdown source={SENTENCES} /> },
        { state: 'a table, no rows', node: <Markdown source={NO_ROWS} /> },
        {
          state: 'one paragraph',
          node: <Markdown source="Refunds share the partner budget with charges; `429` carries `Retry-After`." />,
        },
      ]}
    />
  ),
}

/* A long block, such as a prompt an agent wrote for another: its copy waits in the corner, and the text keeps clear of it. */
const LONG_CODE = `Review the refund route in src/refunds/router.ts. The idempotency key is checked after the partner budget, so a repeated request spends the budget twice. Move the key check first, answer 409 for a repeat within the window, and add a test that sends the same key three times and expects one charge.

Keep the public response shape. Do not change the webhook payloads, and leave the charges route alone.

When done, run \`bun test refunds\` and report the diff in one paragraph.`
/** A long block of code: the copy waits in its corner, and the code keeps clear of it. */
export const LongCode: Story = { args: { source: '```text\n' + LONG_CODE + '\n```' } }

/* A ```mermaid block, drawn: mermaid is fetched the first time one shows, so each waits for its drawing. */
const drawn = async ({ canvasElement }: { canvasElement: HTMLElement }) => {
  const c = within(canvasElement)
  await expect(await c.findByRole('img', { name: 'Diagram' })).toBeInTheDocument()
}

/** A flowchart in a message: drawn at its own size, its source, bigger and copy in the corner. */
export const Flowchart: Story = { args: { source: diagramMessage }, play: drawn }
/** A sequence diagram. */
export const SequenceDiagram: Story = { args: { source: sequence }, play: drawn }
/** Wider than the thread: it scrolls sideways, rather than shrinking until its words can't be read, and opens bigger. */
export const WideDiagram: Story = { args: { source: wide }, play: drawn }
/* Opened bigger, from its corner: over the window, in a Lightbox. */
const bigger = async ({ canvasElement }: { canvasElement: HTMLElement }) => {
  const c = within(canvasElement)
  await c.findByRole('img', { name: 'Diagram' })
  await userEvent.click(c.getByRole('button', { name: 'Open bigger' }))
  await expect(await within(document.body).findByRole('dialog')).toBeInTheDocument()
}
/** Opened bigger: whole, as large as the window has room for. */
export const DiagramBigger: Story = { args: { source: sequence }, play: bigger }
/** In the dark. */
export const DiagramBiggerDark: Story = { args: { source: sequence }, globals: { theme: 'dark' }, play: bigger }
/** A tall one opened bigger: whole where the window is tall enough, else larger than it was, scrolling in its frame. */
export const TallDiagramBigger: Story = { args: { source: diagramMessage }, play: bigger }
/** One wider than any window, opened bigger: larger than it was, scrolling sideways in a frame the window's width. */
export const WideDiagramBigger: Story = { args: { source: wide }, play: bigger }
/** One mermaid can't read: its source, with mermaid's error under it. */
export const BrokenDiagram: Story = {
  args: { source: broken },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(await c.findByRole('note')).toHaveTextContent('Couldn’t draw this diagram')
  },
}
/** While the message streams, a diagram with no closing fence yet is its source; it is drawn once closed. */
export const DiagramWhileStreaming: Story = { args: { source: flowchart.slice(0, -'\n```'.length) } }
/** In the dark, in the dark theme's colours. */
export const DiagramDark: Story = {
  globals: { theme: 'dark' },
  render: () => (
    <>
      <Markdown source={diagramMessage} />
      <Markdown source={sequence} />
    </>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    /* one drawn already (another story's, kept) shows at once, the other when it is drawn */
    await waitFor(() => expect(c.getAllByRole('img', { name: 'Diagram' })).toHaveLength(2))
  },
}
/** Its source, from the switch in its corner. */
export const DiagramSource: Story = {
  args: { source: flowchart },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await c.findByRole('img', { name: 'Diagram' })
    await userEvent.click(c.getByRole('button', { name: 'Source' }))
    await expect(c.getByRole('button', { name: 'Diagram' })).toBeInTheDocument()
  },
}
