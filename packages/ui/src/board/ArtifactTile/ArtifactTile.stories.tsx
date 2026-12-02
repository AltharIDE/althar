import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { STORE_SHOTS, STORE_TITLE } from '../../fixtures/thread/artifacts'
import { TaskStatus } from '../../foundations/vocabulary'
import { laneDecorator } from '../../storybook/lane'
import { BoardCard } from '../BoardCard/BoardCard'
import { ArtifactTile } from './ArtifactTile'

/*
 * An artifact's own chat on the board (ADR-104): asking the person, its
 * question answered on the tile; at work on their answer, in Running; and,
 * before anything is drawn, the board's own card said to be an artifact.
 */

const answer = fn()

const meta = {
  title: 'Board/ArtifactTile',
  component: ArtifactTile,
  decorators: [laneDecorator],
  args: {
    title: STORE_TITLE,
    asks: true,
    word: 'Asks you',
    picture: STORE_SHOTS,
    question: {
      text: 'Which direction should I write the headlines for first?',
      options: [
        { value: 'a', label: 'A' },
        { value: 'b', label: 'B' },
        { value: 'all', label: 'All four' },
      ],
      onAnswer: answer,
    },
    onOpen: fn(),
  },
} satisfies Meta<typeof ArtifactTile>
export default meta
type Story = StoryObj<typeof meta>

/** In Needs you: its latest version, what its chat asks, its choices answered on the tile, not opening it. */
export const Asks: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Asks you')).toBeVisible()
    await userEvent.click(c.getByRole('button', { name: 'Answer B' }))
    await expect(answer).toHaveBeenCalledWith('b')
    await expect(args.onOpen).not.toHaveBeenCalled()
    await userEvent.click(c.getByRole('button', { name: STORE_TITLE }))
    await expect(args.onOpen).toHaveBeenCalled()
  },
}

/** Its press reaches over the whole tile: the picture is the title's button too, and the choices are above it. In a browser only. */
export const PressReaches: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const picture = canvasElement.querySelector('img')
    const box = picture!.getBoundingClientRect()
    await expect(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2)).toBe(
      c.getByRole('button', { name: STORE_TITLE }),
    )
    const choice = c.getByRole('button', { name: 'Answer A' })
    const at = choice.getBoundingClientRect()
    await expect(document.elementFromPoint(at.x + at.width / 2, at.y + at.height / 2)).toBe(choice)
  },
}

/** A question in words alone: said, nothing to press but the tile. */
export const AsksInWords: Story = {
  args: { question: 'What should the headline on the first frame say?' },
}

/** A permission its chat asks: a task's compact card, what it asks in a line, never the command; pressed, it opens the artifact's room. */
export const AsksPermission: Story = {
  render: () => (
    <BoardCard status={TaskStatus.Yours} word="Permission" at="2m" title={STORE_TITLE} why="Wants to run a command" onOpen={fn()} />
  ),
}

/** What can't be undone, by its action. */
export const AsksIrreversible: Story = {
  render: () => (
    <BoardCard status={TaskStatus.Yours} word="Permission" at="2m" title={STORE_TITLE} why="Merge #635. Can’t be undone." onOpen={fn()} />
  ),
}

/** In Running, its chat at work on the answer: still, what it is at under it. */
export const Working: Story = {
  args: { asks: false, word: 'Drawing v2', question: undefined, doing: 'Writing the headlines for B' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Drawing v2')).toBeVisible()
    await expect(c.queryByRole('group')).toBeNull()
  },
}

/** No picture of it yet to show: the artifact's glyph in its place. */
export const NoPicture: Story = {
  args: { asks: false, word: 'Drawing v2', question: undefined, picture: null },
}

/** Before anything is drawn: the board's own card, said to be an artifact, nothing moving. */
export const FirstDrawing: Story = {
  render: () => <BoardCard status={TaskStatus.Running} word="Drawing" artifact at="2m" title={STORE_TITLE} onOpen={fn()} />,
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Artifact')).toBeVisible()
  },
}
