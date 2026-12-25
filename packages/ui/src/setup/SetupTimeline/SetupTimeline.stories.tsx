import type { Meta, StoryObj } from '@storybook/react-vite'
import { useEffect, useRef, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { States } from '../../storybook/States'
import { SettingDrill } from '../SettingParts/SettingDrill'
import { type FolderSetup, SetupTimeline, type SetupTimelineProps } from './SetupTimeline'

/*
 * A repository's setup, opened in place of Running: a task's folder through its life on one wire, each line changed
 * where it is.
 */

const ALTHAR: FolderSetup = {
  by: 'agent',
  copy: ['.env', 'apps/desktop/.env.local'],
  commands: ['bun install --frozen-lockfile', 'bunx electron --version', 'bunx playwright install chromium'],
  teardown: ['docker compose down --volumes'],
}

/** Keeps what the person changes, as the settings do once the runtime says so: theirs from then on. */
function Kept(props: SetupTimelineProps) {
  const [setup, setSetup] = useState(props.setup)
  return (
    <SetupTimeline
      {...props}
      setup={setup}
      onChange={(next) => {
        props.onChange(next)
        setSetup({ ...next, by: 'person' })
      }}
      onClear={() => {
        props.onClear()
        setSetup(null)
      }}
    />
  )
}

const meta = {
  title: 'Setup/SetupTimeline',
  component: SetupTimeline,
  parameters: { layout: 'padded' },
  args: { setup: ALTHAR, onChange: fn(), onClear: fn() },
  render: (args) => (
    <div style={{ maxWidth: 680 }}>
      <SettingDrill title="althar" back="Running" aside="Setup and teardown" onBack={fn()} headingLevel={3}>
        <Kept {...args} />
      </SettingDrill>
    </div>
  ),
} satisfies Meta<typeof SetupTimeline>

export default meta
type Story = StoryObj<typeof meta>

const step = (canvas: HTMLElement, name: string) => within(within(canvas).getByRole('region', { name }))

/** As an agent recorded it: the files copied in, the commands in order, the lead's turn, and what runs as its folder goes. */
export const ByAnAgent: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(step(canvasElement, 'Then it runs, in order').getByRole('button', { name: 'bunx electron --version' })).toBeVisible()
    await expect(c.getByText('The lead starts, and the task works')).toBeVisible()
    await expect(c.getByText('Recorded by an agent as it set a task up; yours once you change it')).toBeVisible()
  },
}

/** The person's, once they changed it: an agent asks before it changes it. */
export const Yours: Story = {
  args: { setup: { ...ALTHAR, by: 'person' } },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Yours: an agent asks before it changes it')).toBeVisible()
  },
}

/** None recorded yet: each step empty, and nothing to hand back. */
export const None: Story = {
  args: { setup: null },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('An agent records one as it first sets a task up')).toBeVisible()
    await expect(c.getByText('Nothing copied')).toBeVisible()
    await expect(c.queryByRole('button', { name: 'Let an agent record it again' })).toBeNull()
  },
}

/** A change that didn't hold says why under the wire. */
export const Failed: Story = {
  args: { error: 'Name each file from the repository’s root, inside it and not in .git, and give at most 20 commands.' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('alert')).toHaveTextContent('inside it and not in .git')
  },
}

/** Letting an agent record it again asks first, as this one goes. */
export const AskingToRecordAgain: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Let an agent record it again' }))
    await expect(c.queryByRole('button', { name: 'Let an agent record it again' })).toBeNull()
    await expect(args.onClear).not.toHaveBeenCalled()
  },
}

/** A line pressed is a field: Enter keeps it, and the setup is the person's from then on. */
export const EditingALine: Story = {
  play: async ({ args, canvasElement }) => {
    const commands = step(canvasElement, 'Then it runs, in order')
    await userEvent.click(commands.getByRole('button', { name: 'bunx electron --version' }))
    const field = commands.getByRole('textbox', { name: 'The command' })
    await expect(field).toHaveFocus()
    await userEvent.clear(field)
    await userEvent.type(field, 'bunx electron-rebuild{Enter}')
    await expect(args.onChange).toHaveBeenCalledOnce()
    await expect(args.onChange).toHaveBeenCalledWith({
      copy: ALTHAR.copy,
      commands: ['bun install --frozen-lockfile', 'bunx electron-rebuild', 'bunx playwright install chromium'],
      teardown: ALTHAR.teardown,
    })
    await expect(within(canvasElement).getByText('Yours: an agent asks before it changes it')).toBeVisible()
  },
}

/** Escape leaves the line as it was, and the blur as its field goes keeps nothing. */
export const Left: Story = {
  play: async ({ args, canvasElement }) => {
    const files = step(canvasElement, 'Copied in from your checkout')
    await userEvent.click(files.getByRole('button', { name: '.env' }))
    await userEvent.type(files.getByRole('textbox', { name: 'The file' }), '.local{Escape}')
    await expect(files.getByRole('button', { name: '.env' })).toBeVisible()
    await expect(args.onChange).not.toHaveBeenCalled()
  },
}

/** A step's foot stays open for several, one after another, until it is left. */
export const AddingSeveral: Story = {
  args: { setup: null },
  play: async ({ args, canvasElement }) => {
    const teardown = step(canvasElement, 'As its folder goes')
    await userEvent.click(teardown.getByRole('button', { name: 'Add a command' }))
    await userEvent.type(teardown.getByRole('textbox', { name: 'Add a command' }), 'docker compose down{Enter}rm -rf .cache{Enter}{Escape}')
    await expect(args.onChange).toHaveBeenCalledTimes(2)
    await expect(args.onChange).toHaveBeenLastCalledWith({ copy: [], commands: [], teardown: ['docker compose down', 'rm -rf .cache'] })
    await expect(teardown.getByText('2 commands')).toBeVisible()
  },
}

/** A command moves up or goes on hover. */
export const MovedAndGone: Story = {
  play: async ({ args, canvasElement }) => {
    const commands = step(canvasElement, 'Then it runs, in order')
    await userEvent.click(commands.getByRole('button', { name: 'Run bunx playwright install chromium earlier' }))
    await expect(args.onChange).toHaveBeenLastCalledWith(
      expect.objectContaining({
        commands: ['bun install --frozen-lockfile', 'bunx playwright install chromium', 'bunx electron --version'],
      }),
    )
    await userEvent.click(commands.getByRole('button', { name: 'Run bunx electron --version no more' }))
    await expect(args.onChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ commands: ['bun install --frozen-lockfile', 'bunx playwright install chromium'] }),
    )
  },
}

/**
 * A line pressed as it first shows, for the grid. Storybook puts the focus down once a story is drawn, which leaves a
 * line as it was: here that blur goes no further, so the line stays open as the person has it.
 */
function Pressed({ setup }: { setup: FolderSetup }) {
  const here = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const cell = here.current
    if (cell === null) return
    const hold = (event: FocusEvent) => event.stopPropagation()
    cell.addEventListener('focusout', hold)
    if (cell.querySelector('form') === null) cell.querySelectorAll<HTMLButtonElement>('[data-line]')[3]?.click()
    return () => cell.removeEventListener('focusout', hold)
  }, [])
  return (
    <div ref={here}>
      <SetupTimeline setup={setup} onChange={fn()} onClear={fn()} />
    </div>
  )
}

export const AllStates: Story = {
  render: () => (
    <States
      size="wide"
      cells={[
        { state: 'by an agent', node: <SetupTimeline setup={ALTHAR} onChange={fn()} onClear={fn()} /> },
        { state: 'yours', node: <SetupTimeline setup={{ ...ALTHAR, by: 'person' }} onChange={fn()} onClear={fn()} /> },
        { state: 'none', node: <SetupTimeline setup={null} onChange={fn()} onClear={fn()} /> },
        {
          state: 'failed',
          node: (
            <SetupTimeline
              setup={{ ...ALTHAR, by: 'person' }}
              onChange={fn()}
              onClear={fn()}
              error="Name each file from the repository’s root, inside it and not in .git."
            />
          ),
        },
        { state: 'editing a line', node: <Pressed setup={ALTHAR} /> },
      ]}
    />
  ),
}

/** The same, at night. */
export const AllStatesDark: Story = { ...AllStates, globals: { theme: 'dark' } }
