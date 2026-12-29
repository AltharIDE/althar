import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, userEvent, within } from 'storybook/test'

import { threadDecorator } from '../../storybook/ThreadFrame'
import { SystemLine, SystemLineDetail, SystemLineRow, SystemLineRows } from './SystemLine'

const meta = {
  title: 'Thread/SystemLine',
  component: SystemLine,
  decorators: [threadDecorator],
  args: { words: 'Queued #1571 and #1572, compacted the context' },
} satisfies Meta<typeof SystemLine>
export default meta
type Story = StoryObj<typeof meta>

const when = (at: string) => ({ at, iso: `2026-12-16T${at}:00Z` })
const queue = 'PR #1571 is in main’s merge queue at e07c1fa: GitHub merges it once the queue’s checks pass.'
const rows = (
  <SystemLineRows>
    <SystemLineRow words="Queued #1571" when={when('20:48')}>
      {queue}
    </SystemLineRow>
    <SystemLineRow words="Compacted the context · 388k → 41k tokens" when={when('20:51')}>
      Seeing two pull requests in for 0.13, one after the other.
    </SystemLineRow>
    <SystemLineRow words="Queued #1572" when={when('20:54')}>
      PR #1572 is in main’s merge queue at 71d0c2b.
    </SystemLineRow>
    <SystemLineRow words="Reconnected" when={when('20:55')} />
  </SystemLineRows>
)

/** Several things between two messages: one line, which opens to a row for each. A row with nothing more to say doesn't open. */
export const Several: Story = {
  args: { children: rows },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement)
    await userEvent.click(canvas.getByRole('button', { name: /^Queued #1571 and #1572/ }))
    await expect(canvas.getAllByRole('listitem')).toHaveLength(4)
    await userEvent.click(canvas.getByRole('button', { name: /^Queued #1571 20:48/ }))
    await expect(canvas.getByText(queue)).toBeInTheDocument()
  },
}

/** One thing alone opens to the whole of it. */
export const One: Story = {
  args: { words: 'Queued #1571', defaultOpen: true, children: <SystemLineDetail>{queue}</SystemLineDetail> },
}

/** What it doesn't open, and what goes on now at its end. */
export const Others: Story = {
  render: () => (
    <>
      <SystemLine
        words="Merged #1571 and #1572"
        said={
          <>
            Merged <a href="https://example.com/1571">#1571</a> and <a href="https://example.com/1572">#1572</a>
          </>
        }
      />
      <SystemLine words="Lost the connection to Anthropic" now="Waiting for the connection">
        <SystemLineDetail>No HTTP response.</SystemLineDetail>
      </SystemLine>
      <SystemLine words="" now="Compacting the context" />
    </>
  ),
}

/** In a narrow column its words are cut, and the whole of them is its title. */
export const Narrow: Story = {
  args: { children: rows },
  decorators: [
    (Told) => (
      <div style={{ maxWidth: 260 }}>
        <Told />
      </div>
    ),
  ],
}
