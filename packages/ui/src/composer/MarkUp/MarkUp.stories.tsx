import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fireEvent, fn, userEvent, within } from 'storybook/test'

import { MARKS } from '../../fixtures/thread/marks'
import { SHOT_BEFORE } from '../../fixtures/thread/shots'
import { MarkUp } from './MarkUp'

const meta = {
  title: 'Composer/MarkUp',
  component: MarkUp,
  parameters: { layout: 'fullscreen' },
  args: {
    src: SHOT_BEFORE.src,
    name: 'refunds-before.png',
    size: { width: 1440, height: 900 },
    onDone: fn(),
    onCancel: fn(),
  },
} satisfies Meta<typeof MarkUp>
export default meta
type Story = StoryObj<typeof meta>

/** The image large, with the three tools and nothing drawn on it yet. */
export const Empty: Story = {}

/** Two pins, a box and an arrow. A pin pressed is chosen, and its note is typed beside it. */
export const Marked: Story = {
  args: { marks: MARKS },
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body)
    const first = canvasElement.ownerDocument.querySelector('[data-mark="pin"]')
    if (first === null) throw new Error('no pin drawn')
    await fireEvent.pointerDown(first)
    const note = await body.findByRole('textbox', { name: 'Note for pin 1' })
    await expect(note).toHaveValue('This message says nothing: name the refused refund')
  },
}
export const MarkedDark: Story = { ...Marked, globals: { theme: 'dark' } }

/** Done gives the marks back as they stand; Remove takes the chosen one off first. */
export const RemovingAMark: Story = {
  args: { marks: MARKS },
  play: async ({ args, canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body)
    const box = canvasElement.ownerDocument.querySelector('[data-mark="box"]')
    if (box === null) throw new Error('no box drawn')
    await fireEvent.pointerDown(box)
    await userEvent.click(body.getByRole('button', { name: 'Remove' }))
    await userEvent.click(body.getByRole('button', { name: 'Done' }))
    await expect(args.onDone).toHaveBeenCalledWith(MARKS.filter((mark) => mark.kind !== 'box'))
  },
}

/** Cancel leaves the marks as they were. */
export const Cancelling: Story = {
  args: { marks: MARKS },
  play: async ({ args, canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body)
    await userEvent.click(body.getByRole('button', { name: 'Cancel' }))
    await expect(args.onCancel).toHaveBeenCalled()
    await expect(args.onDone).not.toHaveBeenCalled()
  },
}
