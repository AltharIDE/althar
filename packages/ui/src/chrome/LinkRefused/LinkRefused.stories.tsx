import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { LinkRefused } from './LinkRefused'

const meta = {
  title: 'Chrome/LinkRefused',
  component: LinkRefused,
  parameters: { layout: 'fullscreen' },
  args: {
    refusal: { kind: 'unknown', project: 'meridian/checkout' },
    onClose: fn(),
    onNewProject: fn(),
    onProject: fn(),
    onTryAgain: fn(),
    onBoard: fn(),
  },
  decorators: [(Story) => <div style={{ minHeight: 420 }}>{Story()}</div>],
} satisfies Meta<typeof LinkRefused>
export default meta
type Story = StoryObj<typeof meta>

/** A link to a project Althar doesn't have: what it names, and New project. */
export const Unknown: Story = {
  play: async ({ args }) => {
    const page = within(document.body)
    await expect(await page.findByRole('dialog', { name: 'This project isn’t in Althar' })).toHaveTextContent(
      'Add meridian/checkout as a project, then open the link again.',
    )
    await userEvent.click(page.getByRole('button', { name: 'New project' }))
    await expect(args.onNewProject).toHaveBeenCalledOnce()
  },
}

/** Its address, long and unbroken, breaks rather than running past the edge. */
export const UnknownByAddress: Story = {
  args: { refusal: { kind: 'unknown', project: 'https://gitlab.example.com/meridian/platform/services/checkout-and-payments' } },
}

/** A repository in two projects: the person picks where the task goes. */
export const Several: Story = {
  args: {
    refusal: {
      kind: 'several',
      project: 'meridian/checkout',
      projects: [
        { id: 'p1', name: 'kestrel', seed: 'proj_kestrel', ink: ProjectInk.Teal },
        { id: 'p2', name: 'Checkout, the release branch', seed: 'proj_release', ink: ProjectInk.Plum },
      ],
    },
  },
  play: async ({ args }) => {
    const page = within(document.body)
    await userEvent.click(await page.findByRole('button', { name: 'Checkout, the release branch' }))
    await expect(args.onProject).toHaveBeenCalledWith('p2')
  },
}

/** A link that names no project. */
export const NoProject: Story = { args: { refusal: { kind: 'no-project' } } }

/** A task longer than a link may draft. */
export const TooLong: Story = { args: { refusal: { kind: 'too-long', most: 8000 } } }

/** A task that starts with a command (/model haiku), which the composer would do on Enter rather than send. */
export const Command: Story = { args: { refusal: { kind: 'command' } } }

/** Althar couldn't look for the project: why, and Try again. */
export const Failed: Story = {
  args: { refusal: { kind: 'failed', why: 'Althar is starting again. Try again in a moment.' } },
  play: async ({ args }) => {
    const page = within(document.body)
    await userEvent.click(await page.findByRole('button', { name: 'Try again' }))
    await expect(args.onTryAgain).toHaveBeenCalledOnce()
  },
}

/** Looking again, as Try again asked: the dialog stays, and its button says so and takes no second press. */
export const FailedLooking: Story = {
  args: { refusal: { kind: 'failed', why: 'Althar is starting again. Try again in a moment.', looking: true } },
  play: async ({ args }) => {
    const page = within(document.body)
    const again = await page.findByRole('button', { name: 'Try again' })
    await expect(again).toHaveAttribute('aria-busy', 'true')
    await userEvent.click(again)
    await expect(args.onTryAgain).not.toHaveBeenCalled()
  },
}

/** A link to a task Althar doesn't have, where the project is here: its board is the way on. */
export const TaskGone: Story = {
  args: { refusal: { kind: 'task-gone', board: { id: 'p1', name: 'kestrel', seed: 'proj_kestrel', ink: ProjectInk.Teal } } },
  play: async ({ args }) => {
    const page = within(document.body)
    await expect(await page.findByRole('dialog', { name: 'This task isn’t in Althar' })).toBeInTheDocument()
    await userEvent.click(page.getByRole('button', { name: 'Open the board' }))
    await expect(args.onBoard).toHaveBeenCalledWith('p1')
  },
}

/** A link to a task no home has, where a home runs an older release that can't look a task up: it may be on that home. */
export const TaskGoneUnsearched: Story = {
  args: {
    refusal: { kind: 'task-gone', board: { id: 'p1', name: 'kestrel', seed: 'proj_kestrel', ink: ProjectInk.Teal }, unsearched: true },
  },
}

/** A link to a task no home has, where one couldn't be looked on: it may be there, and Try again looks again. */
export const TaskGoneUnreached: Story = {
  args: {
    refusal: { kind: 'task-gone', board: { id: 'p1', name: 'kestrel', seed: 'proj_kestrel', ink: ProjectInk.Teal }, unreached: true },
  },
}

/** A link to a task whose project isn't here either: only Close. */
export const TaskGoneNoBoard: Story = { args: { refusal: { kind: 'task-gone', board: null } } }

/** A link to a task that holds more than its task and project, or that isn't a task's at all. */
export const TaskUnread: Story = { args: { refusal: { kind: 'task-unread' } } }
