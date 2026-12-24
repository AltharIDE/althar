import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { PhoneList } from './PhoneList'

const meta = {
  title: 'Setup/Phones/PhoneList',
  component: PhoneList,
  args: {
    workspace: 'This Mac',
    phones: [
      { id: 'dev_1a2b3c4d5e6f708192a3b4c5d6e7f809', name: 'iPhone', paired: 'Today', fresh: true },
      { id: 'dev_9f8e7d6c5b4a39281706f5e4d3c2b1a0', name: 'Pixel 9', paired: '12 Oct' },
      {
        id: 'dev_2b3c4d5e6f708192a3b4c5d6e7f8091a',
        name: 'The old iPhone 13 mini kept in the kitchen drawer for testing',
        paired: '14 Aug',
      },
    ],
    onRemove: fn(),
  },
  render: (args) => (
    <div style={{ width: 420 }}>
      <PhoneList {...args} />
    </div>
  ),
} satisfies Meta<typeof PhoneList>
export default meta
type Story = StoryObj<typeof meta>

/** Each phone with when it paired; Remove asks first, then takes it off. */
export const Phones: Story = {
  play: async ({ canvasElement, args }) => {
    const view = within(canvasElement)
    await expect(view.getByText('Paired just now')).toBeInTheDocument()
    await userEvent.click(view.getAllByRole('button', { name: 'Remove' })[1] as HTMLElement)
    const dialog = within(document.body)
    await expect(dialog.getByText('Remove Pixel 9?')).toBeInTheDocument()
    await userEvent.click(dialog.getAllByRole('button', { name: 'Remove' }).at(-1) as HTMLElement)
    await expect(args.onRemove).toHaveBeenCalledWith('dev_9f8e7d6c5b4a39281706f5e4d3c2b1a0')
  },
}

/** Without Remove, as a window that can't take phones off shows them. */
export const ReadOnly: Story = { args: { onRemove: undefined } }

const iPhone = { id: 'dev_1a2b3c4d5e6f708192a3b4c5d6e7f809', name: 'iPhone', paired: '12 Oct' }
const approvals = { onLetApprove: fn(), onConfirm: fn(), onStop: fn() }

/** A phone that doesn't approve yet: Let it approve, under its name. */
export const ApprovalOff: Story = {
  args: { phones: [{ ...iPhone, approval: { kind: 'off' } }], approvals },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Let it approve' }))
    await expect(args.approvals?.onLetApprove).toHaveBeenCalledWith(iPhone.id)
  },
}

/** Asked: the phone finishes in Althar, within the time left. */
export const ApprovalWaiting: Story = {
  args: { phones: [{ ...iPhone, approval: { kind: 'waiting', left: 272_000 } }], approvals },
}

/** Its key enrolled: the print the phone shows too, where the key is kept, and Confirm. */
export const ApprovalConfirm: Story = {
  args: {
    phones: [
      {
        ...iPhone,
        approval: { kind: 'confirm', print: '3F2A 91C0 7B4E D215', place: 'the Secure Enclave', unlock: 'Face ID or Touch ID' },
      },
      { id: 'dev_9f8e7d6c5b4a39281706f5e4d3c2b1a0', name: 'Pixel 9', paired: '14 Aug', approval: { kind: 'off' } },
    ],
    approvals,
  },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Confirm' }))
    await expect(args.approvals?.onConfirm).toHaveBeenCalledWith(iPhone.id)
  },
}

/** It approves: since when and where its key is; Stop approvals, on hover beside Remove, asks first. */
export const ApprovalOn: Story = {
  args: { phones: [{ ...iPhone, approval: { kind: 'on', since: 'Today', place: 'StrongBox' } }], approvals },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Stop approvals' }))
    const dialog = within(document.body)
    await expect(dialog.getByText('Stop approvals from iPhone?')).toBeInTheDocument()
    await userEvent.click(dialog.getAllByRole('button', { name: 'Stop approvals' }).at(-1) as HTMLElement)
    await expect(args.approvals?.onStop).toHaveBeenCalledWith(iPhone.id)
  },
}
