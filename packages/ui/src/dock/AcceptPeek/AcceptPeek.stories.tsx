import type { Meta, StoryObj } from '@storybook/react-vite'
import type { ReactNode } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { States } from '../../storybook/States'
import { ACCEPT } from '../../fixtures/work/dock'
import { CHECKS_RUNNING } from '../../fixtures/work/outputs'
import { AcceptPeek } from './AcceptPeek'

const meta = {
  title: 'Dock/AcceptPeek',
  component: AcceptPeek,
  decorators: [(Story, { parameters }) => (parameters.pseudo ? Story() : <div style={{ width: 380 }}>{Story()}</div>)],
  args: { ...ACCEPT, onAccept: fn(), onSendBack: fn(), onOpenFile: fn() },
} satisfies Meta<typeof AcceptPeek>
export default meta
type Story = StoryObj<typeof meta>

export const Default: Story = {}
/** No reviewer named, no link to the host, files not links. */
export const Plain: Story = { args: { reviewers: [], url: undefined, onOpenFile: undefined } }
/** A pull request no checks ran on: it says so, and can be accepted. */
export const NoChecks: Story = {
  args: { checks: [] },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('No checks ran on it.')).toBeInTheDocument()
    await expect(c.getByRole('button', { name: /Accept and merge/ })).toBeInTheDocument()
  },
}

export const Accepting: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Open the diff of src/refunds/create.ts' }))
    await expect(args.onOpenFile).toHaveBeenCalledWith('src/refunds/create.ts')
    await userEvent.click(c.getByRole('button', { name: 'Accept and merge' }))
    await expect(args.onAccept).toHaveBeenCalledOnce()
  },
}

/** Accept and merge just pressed: Merging in its place at once. */
export const Merging: Story = {
  args: { standing: 'merging' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('status')).toHaveTextContent('Merging')
    await expect(c.queryByRole('button', { name: 'Accept and merge' })).not.toBeInTheDocument()
  },
}
/** In its branch's merge queue: In the queue in Accept's place, never Accept again. */
export const InTheQueue: Story = {
  args: { standing: 'queued' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('status')).toHaveTextContent('In the queue')
    await expect(c.queryByRole('button', { name: 'Accept and merge' })).not.toBeInTheDocument()
  },
}

export const SendingBack: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Ask for changes' }))
    await userEvent.type(c.getByRole('textbox', { name: 'What should change?' }), 'Return 422, not 409')
    await userEvent.click(c.getByRole('button', { name: 'Send to the lead' }))
    await expect(args.onSendBack).toHaveBeenCalledWith('Return 422, not 409')
    await userEvent.click(c.getByRole('button', { name: 'Ask for changes' }))
    await userEvent.click(c.getByRole('button', { name: 'Cancel' }))
    await expect(c.getByRole('button', { name: 'Accept and merge' })).toBeInTheDocument()
  },
}

/** The lead committed more since: pushed first, before anything can be accepted. */
export const Unpushed: Story = {
  args: { unpushed: 2, onPush: fn() },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('2 commits aren’t on the pull request yet')).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Accept and merge' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Push' }))
    await expect(args.onPush).toHaveBeenCalledOnce()
  },
}

/** The lead's later commits go up on their own (ADR-072): nothing to press, and nothing accepted until they're on it. */
export const Going: Story = {
  args: { going: 1 },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('One commit is going up to the pull request')).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Accept and merge' })).toBeNull()
    await expect(c.queryByRole('button', { name: 'Push' })).toBeNull()
  },
}

/** Commits wait on the branch for Ship: Ship, which reviews them first, and never Accept or Push without them. */
export const Held: Story = {
  args: { held: 2, onShip: fn(), unpushed: 2, onPush: fn() },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('2 commits aren’t shipped yet')).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Accept and merge' })).toBeNull()
    await expect(c.queryByRole('button', { name: 'Push' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Ship' }))
    await expect(args.onShip).toHaveBeenCalledOnce()
  },
}

/** A peek in a cell of the grid as it is in the dock: its parts down a column, as wide as the cell. */
const Peek = ({ children }: { children: ReactNode }) => <div style={{ width: '100%' }}>{children}</div>

export const AllStates: Story = {
  render: (args) => (
    <States
      size="wide"
      cells={[
        {
          state: 'default',
          node: (
            <Peek>
              <AcceptPeek {...args} />
            </Peek>
          ),
        },
        {
          state: 'plain',
          node: (
            <Peek>
              <AcceptPeek {...args} {...Plain.args} />
            </Peek>
          ),
        },
        {
          state: 'a check still running',
          node: (
            <Peek>
              <AcceptPeek {...args} checks={CHECKS_RUNNING} />
            </Peek>
          ),
        },
        {
          state: 'accepting',
          node: (
            <Peek>
              <AcceptPeek {...args} accepting />
            </Peek>
          ),
        },
        {
          state: 'sending back',
          node: (
            <Peek>
              <AcceptPeek {...args} sendingBack />
            </Peek>
          ),
        },
        {
          state: 'a commit to push',
          node: (
            <Peek>
              <AcceptPeek {...args} unpushed={1} onPush={() => {}} />
            </Peek>
          ),
        },
        {
          state: 'pushing',
          node: (
            <Peek>
              <AcceptPeek {...args} unpushed={2} onPush={() => {}} pushing />
            </Peek>
          ),
        },
        {
          state: 'a commit going up',
          node: (
            <Peek>
              <AcceptPeek {...args} going={1} />
            </Peek>
          ),
        },
        {
          state: 'commits held for Ship',
          node: (
            <Peek>
              <AcceptPeek {...args} held={2} onShip={() => {}} />
            </Peek>
          ),
        },
        {
          state: 'accept failed',
          node: (
            <Peek>
              <AcceptPeek {...args} error="GitHub refused the merge: the branch is behind main." />
            </Peek>
          ),
        },
      ]}
    />
  ),
}
