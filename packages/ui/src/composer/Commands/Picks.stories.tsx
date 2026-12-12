import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { Composer } from '../Composer/Composer'
import type { ComposerCommand } from './commands'
import type { ComposerPick, PickSource } from './picks'

/*
 * A slash at the start of any word in a composer: the skills and commands the
 * conversation's agent has, filtered as the name is typed, skills apart from
 * the agent's own. One taken goes in the words as a chip, and the person goes
 * on writing. At the message's start they come under Althar's own commands.
 */

const SKILLS: ComposerPick[] = [
  { name: 'review', does: 'Review the change on this branch for bugs and missed cases', group: 'Skills', icon: 'knowledge' },
  { name: 'release-notes', does: 'Draft the release notes from merged pull requests', group: 'Skills', icon: 'knowledge' },
  { name: 'figma:implement-design', does: 'Build a Figma frame with the project’s components', group: 'Skills', icon: 'knowledge' },
  {
    name: 'storybook-screenshots-in-light-and-dark-for-every-changed-component',
    does: 'Take headless screenshots of each story a change touches, in both appearances, at 1×',
    group: 'Skills',
    icon: 'knowledge',
  },
]

const AGENT: ComposerPick[] = [
  { name: 'init', does: 'Write a CLAUDE.md for this repository', group: 'Claude Code’s commands', icon: 'terminal' },
  { name: 'security-review', does: 'Check the pending changes for security issues', group: 'Claude Code’s commands', icon: 'terminal' },
  { name: 'pr-comments', does: 'Read the comments on this pull request', group: 'Claude Code’s commands', icon: 'terminal' },
]

const said: PickSource = { sign: '/', picks: [...SKILLS, ...AGENT] }

const notStarted: PickSource = {
  sign: '/',
  picks: SKILLS.slice(0, 3),
  note: 'Claude Code hasn’t started yet. These are the skills in your folders.',
}

const goal: ComposerCommand = {
  name: 'goal',
  does: 'Keep the lead working toward an objective',
  icon: 'goal',
  takes: 'what the lead should keep working toward',
  action: (words) => (words === '' ? null : 'Set the goal'),
  run: fn(),
}

function Example({ initial, picks, commands }: { initial: string; picks: PickSource[]; commands?: ComposerCommand[] }) {
  const [value, setValue] = useState(initial)
  return (
    <div style={{ width: 620, paddingTop: 16 }}>
      <Composer
        value={value}
        onChange={setValue}
        onSubmit={fn()}
        placeholder="Tell Claude Code something"
        picks={picks}
        {...(commands === undefined ? {} : { commands })}
      />
    </div>
  )
}

const meta = {
  title: 'Composer/Picks',
  component: Example,
  args: { initial: 'Before you push, run /', picks: [said] },
} satisfies Meta<typeof Example>
export default meta
type Story = StoryObj<typeof meta>

const focus = async ({ canvasElement }: { canvasElement: HTMLElement }) => {
  const field = within(canvasElement).getByRole('textbox') as HTMLTextAreaElement
  field.focus()
  field.setSelectionRange(field.value.length, field.value.length)
}

/** A slash mid-sentence: the person's skills, then the agent's own commands, each with what it does. */
export const Open: Story = { play: focus }

/** Narrowed as the name is typed, by name alone: names that start with it first, then those with a word that does. */
export const Narrowed: Story = { args: { initial: 'Before you push, run /re' }, play: focus }

/** At the message's start: Althar's own commands first, then the agent's. */
export const AtTheStart: Story = { args: { initial: '/', commands: [goal] }, play: focus }

/** Before the agent has said what it has: the skills in the person's folders, and a line saying so. */
export const NotStarted: Story = { args: { initial: 'Use /', picks: [notStarted] }, play: focus }

/** Taken: a chip in the words, written around. */
export const Chip: Story = {
  args: { initial: 'Before you push, run /review on the change, then /release-notes for 0.13' },
}

/** By keys: the arrows move, Enter puts the skill in the words with a space after it, and nothing is sent. */
export const ByKeys: Story = {
  args: { initial: '' },
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole('textbox') as HTMLTextAreaElement
    await userEvent.click(field)
    await userEvent.keyboard('Please /rel')
    const list = within(canvasElement).getByRole('listbox', { name: 'Commands' })
    await expect(within(list).getAllByRole('option')[0]?.textContent).toContain('/release-notes')
    await userEvent.keyboard('{Enter}')
    await expect(field.value).toBe('Please /release-notes ')
    await expect(within(canvasElement).queryByRole('listbox')).toBeNull()
    await userEvent.keyboard('for 0.13')
    await expect(field.value).toBe('Please /release-notes for 0.13')
  },
}

/** A path is only words: nothing it could be, nothing opens. */
export const APath: Story = {
  args: { initial: 'Look in /usr/local' },
  play: async (context) => {
    await focus(context)
    await expect(within(context.canvasElement).queryByRole('listbox')).toBeNull()
  },
}

/** A route that only a word of a skill's name starts with: the list shows it, and Enter sends the words as they are. */
export const ARoute: Story = {
  args: { initial: '', picks: [{ sign: '/', picks: [{ name: 'rapid-api', does: 'Scaffold an API route', group: 'Skills' }] }] },
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole('textbox') as HTMLTextAreaElement
    await userEvent.click(field)
    await userEvent.keyboard('Fix the handler for /api')
    await expect(within(canvasElement).getByRole('listbox')).toBeVisible()
    await userEvent.keyboard('{Enter}')
    await expect(field.value).toBe('Fix the handler for /api')
  },
}

const MANY: ComposerPick[] = Array.from({ length: 40 }, (_, index) => ({
  name: `skill-${String(index + 1).padStart(2, '0')}`,
  does: `What skill ${index + 1} does, in a line`,
  group: index < 30 ? 'Skills' : 'Claude Code’s commands',
  icon: index < 30 ? 'knowledge' : 'terminal',
}))

/** A long list: the row the keys are on stays in sight as they move past its edge, and up from the first to the last. */
export const ALongList: Story = {
  args: { initial: 'Run /', picks: [{ sign: '/', picks: MANY }] },
  play: async (context) => {
    await focus(context)
    await userEvent.keyboard('{ArrowUp}')
    const options = within(context.canvasElement).getAllByRole('option')
    const last = options.at(-1)
    await expect(last).toHaveAttribute('aria-selected', 'true')
    const list = within(context.canvasElement).getByRole('listbox')
    const box = list.getBoundingClientRect()
    const row = last?.getBoundingClientRect()
    await expect(row !== undefined && row.bottom <= box.bottom + 1 && row.top >= box.top - 1).toBe(true)
  },
}
