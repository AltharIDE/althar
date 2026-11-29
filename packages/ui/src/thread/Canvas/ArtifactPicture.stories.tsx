import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { STORE_SHOTS, STORE_TITLE } from '../../fixtures/artifacts'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { ArtifactDrawing } from './ArtifactDrawing'
import { ArtifactPicture } from './ArtifactPicture'

/*
 * An artifact in the thread that started it (ADR-104): drawing its first
 * version, its latest as a picture, a later version arrived, and the earlier
 * folded to a line. Then its room's canvas while its chat draws, large.
 */

const meta = {
  title: 'Thread/ArtifactPicture',
  component: ArtifactPicture,
  decorators: [threadDecorator],
  args: { title: STORE_TITLE, version: 1, drawing: false, when: 'just now', picture: STORE_SHOTS, onOpen: fn(), onBeside: fn() },
} satisfies Meta<typeof ArtifactPicture>
export default meta
type Story = StoryObj<typeof meta>

/** Its chat drawing the first version: the room's drawing, small; nothing drawn to open beside yet, Open to its room. */
export const Drawing: Story = {
  args: { version: null, drawing: true },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Drawing')).toBeVisible()
    await expect(c.queryByRole('button', { name: 'Beside' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Open' }))
    await expect(args.onOpen).toHaveBeenCalled()
  },
}

/** Its first version: the picture as large as the conversation, its version and when, Beside and Open. */
export const Published: Story = {
  args: { note: 'Four directions, five frames each, placeholder headlines' },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('v1 · just now')).toBeVisible()
    await userEvent.click(c.getByRole('button', { name: `Open ${STORE_TITLE}` }))
    await expect(args.onBeside).toHaveBeenCalled()
  },
}

/** Its chat at work on the next version: the latest still shows, the caption says what is coming. */
export const DrawingNext: Story = {
  args: { version: 2, drawing: true },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Drawing v3')).toBeVisible()
  },
}

/** A later version, arrived where it started: said over it. */
export const Arrived: Story = {
  args: { version: 2, arrived: 2, when: '1m ago', note: 'Headlines written on every frame; B is the one I’d pick' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Its chat drew v2')).toBeVisible()
  },
}

/** An earlier version, with a later one below: a line that points on. */
export const Folded: Story = {
  args: { folded: { latest: 2 } },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('v2 below')).toBeVisible()
    await userEvent.click(c.getByRole('button', { name: /v1/ }))
    await expect(args.onBeside).toHaveBeenCalled()
  },
}

/** No picture of it to show (a document): its kind's glyph in its place. */
export const NoPicture: Story = {
  args: { picture: null, kind: 'markdown', title: 'Release notes for the first beta' },
}

/** Its room's canvas while its chat draws the first version: the boards, rings going out from the point, its title under them. */
export const Room: Story = {
  render: () => (
    <div style={{ width: 900, height: 640 }}>
      <ArtifactDrawing scale="room" title={STORE_TITLE} />
    </div>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(await c.findByText(STORE_TITLE)).toBeVisible()
    await expect(c.getByText('First version')).toBeVisible()
  },
}

/** The same, in a short place, as the room stacked under its chat: its title alone, on one line. */
export const RoomShort: Story = {
  render: () => (
    <div style={{ width: 700, height: 320 }}>
      <ArtifactDrawing scale="room" title={STORE_TITLE} still />
    </div>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(await c.findByText(STORE_TITLE)).toBeVisible()
    await expect(c.getByText('First version')).not.toBeVisible()
  },
}
