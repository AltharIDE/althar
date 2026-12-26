import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { STORE_SHOTS, STORE_TITLE } from '../../fixtures/thread/artifacts'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { ArtifactPicture } from './ArtifactPicture'

/*
 * An artifact in the thread that started it (ADR-104): drawing its first
 * version, its latest as a picture, a later version arrived, and the earlier
 * folded to a line.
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

/** A name and a note with no space to break at: the name is cut, the note broken, and the thread is no wider for them. */
export const LongWords: Story = {
  args: { title: 'ScreensForTheStoreListing'.repeat(8), note: 'https://partners.example/screens/'.repeat(8) },
  play: async ({ canvasElement }) => {
    const picture = within(canvasElement).getByRole('figure')
    await expect(picture.scrollWidth).toBeLessThanOrEqual(picture.clientWidth)
  },
}

/** Named in Arabic, its note in Hebrew: each reads from its right. */
export const FromTheRight: Story = {
  args: { title: 'شاشات المتجر v2', note: 'לקטות המסך, והסימן החדש.' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByTitle('شاشات المتجر v2')).toHaveAttribute('dir', 'auto')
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

/** Its chat asks something before it draws anything: said in the place of a version. */
export const Asks: Story = { args: { version: null, drawing: false, asks: true, picture: null } }
