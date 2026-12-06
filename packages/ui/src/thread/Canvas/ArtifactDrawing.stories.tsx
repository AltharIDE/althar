import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, within } from 'storybook/test'

import { STORE_TITLE } from '../../fixtures/thread/artifacts'
import { ArtifactDrawing } from './ArtifactDrawing'

/*
 * An artifact's room while its chat draws the first version (ADR-104): its
 * boards in halftone, rings going out from the point across them, what it is
 * under them; laid out for the room's size, wide, tall and short.
 */

const meta = {
  title: 'Thread/ArtifactDrawing',
  component: ArtifactDrawing,
  args: { scale: 'room', title: STORE_TITLE },
  parameters: { layout: 'fullscreen' },
} satisfies Meta<typeof ArtifactDrawing>
export default meta
type Story = StoryObj<typeof meta>

const sized = (width: number, height: number) => (Story: () => React.ReactNode) => <div style={{ width, height }}>{Story()}</div>

/** The room's canvas in a usual window: a row of boards, its title under them. */
export const Room: Story = {
  decorators: [sized(900, 660)],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(await c.findByText(STORE_TITLE)).toBeVisible()
    await expect(c.getByText('First version')).toBeVisible()
  },
}

/** Tall and narrow, its chat dragged wide: two by two. */
export const Tall: Story = { decorators: [sized(460, 660)] }

/** Short, as the room stacked under its chat: its title alone, on one line. */
export const Short: Story = {
  decorators: [sized(700, 320)],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(await c.findByText(STORE_TITLE)).toBeVisible()
    await expect(c.getByText('First version')).not.toBeVisible()
  },
}

/** With motion reduced: still, a ring half way out. */
export const Still: Story = { args: { still: true }, decorators: [sized(900, 660)] }
