import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import {
  ALL_PAUSED,
  AS_THEY_COME,
  AUTOMATIONS,
  BUGS,
  MORNING_REVIEW,
  NIGHTLY_BUMP,
  STARTERS,
  WEEKLY_E2E,
} from '../../fixtures/work/automations'
import { AutomationRunState } from '../../foundations/vocabulary'
import { States } from '../../storybook/States'
import { Automations } from './Automations'

const meta = {
  title: 'Screens/Automations',
  component: Automations,
  parameters: { layout: 'fullscreen' },
  // On the project's ground, as its tab shows it under the header.
  decorators: [
    (Story) => (
      <div style={{ background: 'var(--n-2)', height: '100vh' }}>
        <Story />
      </div>
    ),
  ],
  args: { automations: AUTOMATIONS, onOpen: fn(), onNew: fn(), onPauseAll: fn(), starters: STARTERS },
} satisfies Meta<typeof Automations>
export default meta
type Story = StoryObj<typeof meta>

/**
 * One list, in the order given: the one that paused itself first, violet, saying why; one paused by you, quiet; one
 * running, its chip live; and those that run as something happens, watching, each chip marking what starts it. Each
 * opens as its own page.
 */
export const AGoodMorning: Story = {
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('heading', { name: 'Automations' })).toBeInTheDocument()
    // No groups: every card in one list, as they were given.
    await expect(c.queryByRole('region')).toBeNull()
    await expect(c.getAllByRole('heading')).toHaveLength(1)
    await expect(c.getAllByRole('article').map((card) => within(card).getAllByRole('button')[0]?.textContent)).toEqual(
      AUTOMATIONS.map((one) => one.name),
    )
    await expect(c.getByText('When a pull request opens')).toBeInTheDocument()
    await expect(c.getByText('When the default branch’s checks fail')).toBeInTheDocument()
    await expect(c.getByText('When an issue is labelled “bug”')).toBeInTheDocument()
    await expect(c.getAllByText('Watching')).toHaveLength(2)
    await expect(c.getByText(/Failed three Sundays running/)).toBeInTheDocument()
    await expect(c.getByText('Running since 9:21')).toBeInTheDocument()
    await expect(c.getByText('Hasn’t run yet')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Morning review' }))
    await expect(args.onOpen).toHaveBeenCalledWith('auto_review')
    await userEvent.click(c.getByRole('button', { name: 'New automation' }))
    await expect(args.onNew).toHaveBeenCalled()
  },
}

/** Its last runs, as marks: each says when and what came of it, to the pointer and the keyboard. */
export const ItsRuns: Story = {
  args: { automations: [MORNING_REVIEW] },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const marks = c.getByRole('list', { name: 'Its last 7 runs' })
    await expect(within(marks).getAllByRole('listitem')).toHaveLength(7)
    // After its name, the oldest first.
    c.getByRole('button', { name: 'Morning review' }).focus()
    await userEvent.tab()
    await waitFor(() => expect(within(marks).getByRole('listitem', { name: 'Mon 9:00 · No new pull requests' })).toHaveFocus())
    await expect(c.getByText('Review #264')).toBeInTheDocument()
  },
}

/** One that ran once is finished: a check on its chip, its date, and its run. */
export const OneFinished: Story = {
  args: {
    automations: [
      {
        ...NIGHTLY_BUMP,
        id: 'auto_once',
        name: 'Check the error rate',
        when: 'Once, on Fri 4 Dec at 9:00',
        standing: 'Finished',
        tone: 'quiet',
        paused: false,
        finished: true,
        prompt: 'Check the error rate since the release and write it up.',
        runs: [{ id: 'run_once', state: AutomationRunState.Made, at: 'Fri 9:02', words: 'Check the error rate, 4 Dec' }],
      },
    ],
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Finished')).toBeInTheDocument()
    await expect(c.getByText('Once, on Fri 4 Dec at 9:00')).toBeInTheDocument()
  },
}

/** A few runs leave the rest of the strip empty, the newest on the right. */
/** One named and asked in Hebrew and Arabic: each line reads from its right. */
export const FromTheRight: Story = {
  args: {
    automations: [
      { ...NIGHTLY_BUMP, name: 'הערות גרסה 2.4 לצוות', prompt: 'اكتب ملاحظات الإصدار، ثم أرسلها إلى فريق Kestrel قبل الساعة 9:00.' },
    ],
  },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('button', { name: 'הערות גרסה 2.4 לצוות' })).toHaveAttribute('dir', 'auto')
  },
}

export const AFewRuns: Story = { args: { automations: [NIGHTLY_BUMP] } }

/** Pause them all from the menu; once paused, a band under the head says so, with Resume all, and every card goes quiet. */
function Pausing() {
  const [paused, setPaused] = useState(false)
  return (
    <Automations
      automations={paused ? ALL_PAUSED : AUTOMATIONS}
      onOpen={() => {}}
      onNew={() => {}}
      allPaused={paused}
      onPauseAll={setPaused}
    />
  )
}

export const PausingAll: Story = {
  render: () => <Pausing />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'More' }))
    await userEvent.click(await within(document.body).findByRole('menuitem', { name: 'Pause all automations' }))
    const band = c.getByRole('status', { name: 'Every automation is paused' })
    await expect(within(band).getByText('Runs under way finish.')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'More' }))
    await expect(await within(document.body).findByRole('menuitem', { name: 'Resume all' })).toBeInTheDocument()
    await userEvent.keyboard('{Escape}')
    await userEvent.click(within(band).getByRole('button', { name: 'Resume all' }))
    await expect(c.queryByRole('status', { name: 'Every automation is paused' })).toBeNull()
  },
}

/** All paused: the band, with its pause mark and Resume all; every card lies flat and faded, but the one that paused itself, which still waits on you. */
export const AllPaused: Story = {
  args: { automations: ALL_PAUSED, allPaused: true },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    const band = c.getByRole('status', { name: 'Every automation is paused' })
    await userEvent.click(within(band).getByRole('button', { name: 'Resume all' }))
    await expect(args.onPauseAll).toHaveBeenCalledWith(false)
    await expect(c.getAllByText('Paused').length).toBeGreaterThan(0)
  },
}

/** While Althar isn't opened at login, one quiet line says where they run, with the way to have it so. */
export const WhereTheyRun: Story = {
  args: { where: true, onOpenAtLogin: fn() },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText(/Only while Althar is open\./)).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Open Althar at login' }))
    await expect(args.onOpenAtLogin).toHaveBeenCalled()
  },
}

/**
 * None yet: what they are for, a few to start from, each opening a new one
 * filled in, and New automation for a blank one, or what to say to the
 * coordinator. Nothing is said about where they run until there is one, and
 * there is nothing to pause.
 */
export const NoneYet: Story = {
  args: { automations: [], where: true, onOpenAtLogin: fn() },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('heading', { name: 'Nothing runs by itself yet' })).toBeInTheDocument()
    await expect(c.getByRole('heading', { name: 'Start from one of these' })).toBeInTheDocument()
    await expect(c.getByText('“every weekday at 9, review the new pull requests”')).toBeInTheDocument()
    await expect(c.queryByText(/Only while Althar is open/)).toBeNull()
    await expect(c.queryByRole('button', { name: 'More' })).toBeNull()
    await expect(c.getAllByRole('button', { name: 'New automation' })).toHaveLength(1)
    await userEvent.click(c.getByRole('button', { name: /^Review pull requests that ask for my review/ }))
    await expect(args.onNew).toHaveBeenLastCalledWith('reviews')
    await userEvent.click(c.getByRole('button', { name: 'New automation' }))
    await expect(args.onNew).toHaveBeenLastCalledWith()
  },
}

/** One on a schedule of a kind a newer Althar has, which this one doesn't know: said so, in its place, and the rest of its card as any. */
export const ANewerKindOfSchedule: Story = {
  args: {
    automations: [
      {
        id: 'auto_monthly',
        name: 'Monthly changelog',
        when: 'A newer kind of schedule',
        standing: 'Next on 1 Jan 9:00',
        tone: 'quiet',
        paused: false,
        prompt: 'Write up what merged last month as a changelog entry, in our usual voice.',
        runs: [{ id: 'm1', state: AutomationRunState.Made, at: '1 Dec 9:00', words: 'Changelog for November' }],
      },
      MORNING_REVIEW,
    ],
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('A newer kind of schedule')).toBeInTheDocument()
    await expect(c.getByText('Every weekday at 9:00')).toBeInTheDocument()
  },
}

/**
 * One on its own doesn't fill a row: the starters fill out the rest of it beside the card, dashed and quiet, each one
 * press from a new one filled in, whatever starts them. As many as the row has room for: two at three to a row, one at
 * two.
 */
export const OneWithIdeas: Story = {
  args: { automations: [MORNING_REVIEW] },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: /^Nightly dependency check/ }))
    await expect(args.onNew).toHaveBeenLastCalledWith('dependencies')
    await expect(c.getByRole('button', { name: /^Review pull requests that ask for my review/ })).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: /^Fix failing checks/ })).toBeNull()
  },
}

/** Two leave room for one beside them, where three fit to a row; a starter already made, by its name, isn't offered again. */
export const TwoWithAnIdea: Story = {
  args: {
    automations: [NIGHTLY_BUMP, { ...MORNING_REVIEW, id: 'auto_triage', name: 'Triage new issues' }],
  },
}

/** A whole row of their own: no starters beside them. */
export const ARowOfThree: Story = {
  args: { automations: AUTOMATIONS.slice(0, 3) },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('button', { name: /^Nightly dependency check/ })).toBeNull()
    await expect(c.queryByRole('button', { name: /^Review pull requests that ask for my review/ })).toBeNull()
  },
}

/** Only those that run as something happens: in the one list as any, their starters beside them. */
export const AsThingsHappen: Story = {
  args: { automations: [AS_THEY_COME, BUGS] },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Watching')).toBeInTheDocument()
    await expect(c.getByText('When an issue is labelled “bug”')).toBeInTheDocument()
    await expect(c.getByRole('button', { name: /^Nightly dependency check/ })).toBeInTheDocument()
  },
}

/** What went wrong with the last thing asked of them, under the head. */
export const Failed: Story = { args: { error: 'Althar couldn’t pause them. Try again.' } }

/** Without a way to make or pause them, only the cards. */
export const ReadOnly: Story = { args: { onNew: undefined, onPauseAll: undefined } }

export const AllStates: Story = {
  render: (args) => (
    <States
      size="wide"
      cells={[
        { state: 'a good morning', node: <Automations {...args} /> },
        { state: 'paused itself', node: <Automations {...args} automations={[WEEKLY_E2E]} /> },
        { state: 'all paused', node: <Automations {...args} automations={ALL_PAUSED.slice(0, 3)} allPaused /> },
        { state: 'where they run', node: <Automations {...args} automations={[MORNING_REVIEW]} where onOpenAtLogin={() => {}} /> },
        { state: 'none yet', node: <Automations {...args} automations={[]} /> },
      ]}
    />
  ),
}
