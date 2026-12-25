import type { Meta, StoryObj } from '@storybook/react-vite'
import { type ReactNode, useState } from 'react'
import { expect, fireEvent, fn, userEvent, waitFor, within } from 'storybook/test'

import { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { States } from '../../storybook/States'
import { ProjectPulse, type ProjectPulseProps } from './ProjectPulse'
import { dayOf, type PulseDay } from './pulse'

/* The day the stories are drawn on, a Thursday: the grid's last column ends with it. */
const TODAY = new Date(2026, 11, 10)

/* The other projects on this Mac, by the ink each has. */
const TAKEN = { [ProjectInk.Clay]: 'Halyard', [ProjectInk.Moss]: 'Tessera', [ProjectInk.Ochre]: 'Ferrous' }

/*
 * Half a year of a project's merges, as the read sends them: only the days some merged on. More on weekdays, a quiet
 * week in August, and its busiest day a Friday at the end of October. The same every time.
 */
const DAYS: ReadonlyArray<PulseDay> = (() => {
  let seed = 7
  const next = () => {
    seed = (seed * 16807) % 2147483647
    return seed / 2147483647
  }
  const days: PulseDay[] = []
  for (let back = 181; back >= 0; back--) {
    const at = new Date(TODAY.getFullYear(), TODAY.getMonth(), TODAY.getDate() - back)
    const weekend = at.getDay() === 0 || at.getDay() === 6
    const quiet = at.getMonth() === 7 && at.getDate() >= 10 && at.getDate() < 17
    const grown = 0.6 + ((181 - back) / 181) * 1.4
    const merged =
      dayOf(at) === '2026-10-30' ? 8 : quiet ? 0 : Math.min(7, Math.max(0, Math.round((weekend ? next() * 1.4 - 0.6 : next() * 4) * grown)))
    if (merged > 0) days.push({ day: dayOf(at), merged })
  }
  return days
})()

/* As a consumer keeps it: a new name or ink shows at once. */
function Kept(args: ProjectPulseProps) {
  const [name, setName] = useState(args.name)
  const [ink, setInk] = useState(args.ink)
  return (
    <ProjectPulse
      {...args}
      name={name}
      ink={ink}
      onRename={(next) => {
        setName(next)
        void args.onRename(next)
      }}
      onInk={(next) => {
        setInk(next)
        args.onInk(next)
      }}
    />
  )
}

/* At a settings page's width. */
function Page({ children }: { children: ReactNode }) {
  return <div style={{ width: 720, maxWidth: '100%' }}>{children}</div>
}

const meta = {
  title: 'Setup/ProjectPulse',
  component: ProjectPulse,
  args: {
    name: 'Kestrel',
    seed: 'kestrel',
    ink: ProjectInk.Teal,
    taken: TAKEN,
    days: DAYS,
    since: new Date(2025, 2, 4),
    today: TODAY,
    onRename: fn(),
    onInk: fn(),
  },
  render: (args) => (
    <Page>
      <Kept {...args} />
    </Page>
  ),
} satisfies Meta<typeof ProjectPulse>
export default meta
type Story = StoryObj<typeof meta>

/** At rest: its mark and name, what merged since the grid began, the grid in its ink, and its busiest day under it. */
export const AtRest: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('textbox', { name: 'Name' })).toHaveValue('Kestrel')
    const total = DAYS.filter((one) => one.day >= '2026-06-15').reduce((sum, one) => sum + one.merged, 0)
    await expect(c.getByText(`${total} merged since Jun`)).toBeInTheDocument()
    await expect(c.getByRole('img', { name: `${total} merged over 26 weeks` })).toBeInTheDocument()
    await expect(c.getByText('Busiest: Fri 30 Oct · 8 merged')).toBeInTheDocument()
    await expect(c.getByRole('radio', { name: 'Teal' })).toBeChecked()
    await expect(c.getByRole('radio', { name: 'Clay, Halyard’s' })).not.toBeChecked()
  },
}

/** A day pointed at says what merged on it, in place of the busiest; leaving the grid puts the busiest back. */
export const DayPointedAt: Story = {
  args: { defaultPointed: '2026-12-07' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const merged = DAYS.find((one) => one.day === '2026-12-07')?.merged ?? 0
    await expect(c.getByText(`Mon 7 Dec · ${merged === 0 ? 'nothing merged' : `${merged} merged`}`)).toBeInTheDocument()
    const grid = c.getByRole('img')
    await userEvent.hover(grid.querySelector('[data-day="0"]') ?? grid)
    await expect(c.getByText(/^Mon 15 Jun · /)).toBeInTheDocument()
    await userEvent.unhover(grid)
    await expect(c.getByText('Busiest: Fri 30 Oct · 8 merged')).toBeInTheDocument()
  },
}

/** Until the pulse is read, or where it couldn't be: the grid drawn empty, nothing counted, nothing said under it. */
export const Empty: Story = {
  args: { days: null },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByText(/merged since/)).toBeNull()
    await expect(c.getByRole('img', { name: 'Merged work over 26 weeks' }).querySelectorAll('[data-level="0"]')).toHaveLength(179)
    await expect(c.queryByText(/^Busiest/)).toBeNull()
  },
}

/** A project made this autumn counts from the month it was made. */
export const NewProject: Story = {
  args: { since: new Date(2026, 10, 18), days: DAYS.filter((one) => one.day >= '2026-11-18') },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText(/ merged since Nov$/)).toBeInTheDocument()
  },
}

/** Surprise me: an ink it didn't have is chosen at once, and the strip rolls a whole way round and more to land on it. */
export const Rolling: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Surprise me' }))
    await expect(args.onInk).toHaveBeenCalledOnce()
    await expect(args.onInk).not.toHaveBeenCalledWith(ProjectInk.Teal)
    await expect(c.getByRole('radiogroup', { name: 'Colour' })).toHaveAttribute('data-rolling')
    // A second press while it rolls changes nothing.
    await userEvent.click(c.getByRole('button', { name: 'Surprise me' }))
    await expect(args.onInk).toHaveBeenCalledOnce()
    // Its end heard, it lands.
    await fireEvent.transitionEnd(c.getByRole('radiogroup', { name: 'Colour' }))
    await waitFor(() => expect(c.getByRole('radiogroup', { name: 'Colour' })).not.toHaveAttribute('data-rolling'))
  },
}

/** Another ink by a press on its dot, a step either way, or the arrows; each is chosen at once. */
export const ChoosingAnInk: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    // One pointer through the play, so it leaves each dot it was on before the next press.
    const user = userEvent.setup()
    await user.click(c.getByRole('radio', { name: 'Rose' }))
    await expect(args.onInk).toHaveBeenCalledWith(ProjectInk.Rose)
    await expect(c.getByRole('radio', { name: 'Rose' })).toHaveFocus()
    // Radix moves focus on a timeout and chooses only while the arrow is held, as a person's key is: press, wait, release.
    await user.keyboard('{ArrowRight>}')
    await new Promise((r) => setTimeout(r, 30))
    await user.keyboard('{/ArrowRight}')
    await waitFor(() => expect(args.onInk).toHaveBeenLastCalledWith(ProjectInk.Brick))
    await user.click(c.getByRole('button', { name: 'The ink before' }))
    await expect(args.onInk).toHaveBeenLastCalledWith(ProjectInk.Rose)
    await user.click(c.getByRole('button', { name: 'The ink before' }))
    // Round the wheel: before rose is plum.
    await expect(args.onInk).toHaveBeenLastCalledWith(ProjectInk.Plum)
    await expect(c.getByRole('radio', { name: 'Plum' })).toBeChecked()
  },
}

/** Renamed in place: Enter keeps the name, trimmed, and focus leaving keeps it too. */
export const Renaming: Story = {
  play: async ({ args, canvasElement }) => {
    const field = within(canvasElement).getByRole('textbox', { name: 'Name' })
    await userEvent.clear(field)
    await userEvent.type(field, '  Refunds v2 {Enter}')
    await expect(args.onRename).toHaveBeenCalledWith('Refunds v2')
    await expect(field).toHaveValue('Refunds v2')
    await userEvent.type(field, ' API')
    await userEvent.tab()
    await expect(args.onRename).toHaveBeenLastCalledWith('Refunds v2 API')
  },
}

/** Enter that finishes what an input method is composing is the input method's; the next one keeps the name. */
export const Composing: Story = {
  play: async ({ args, canvasElement }) => {
    const field = within(canvasElement).getByRole('textbox', { name: 'Name' })
    await userEvent.type(field, ' 2')
    await fireEvent.keyDown(field, { key: 'Enter', isComposing: true })
    await fireEvent.keyDown(field, { key: 'Escape', isComposing: true })
    await expect(args.onRename).not.toHaveBeenCalled()
    await expect(field).toHaveValue('Kestrel 2')
    await userEvent.keyboard('{Enter}')
    await expect(args.onRename).toHaveBeenCalledWith('Kestrel 2')
  },
}

/** Escape puts back what was typed; the same name again changes nothing. */
export const PuttingItBack: Story = {
  play: async ({ args, canvasElement }) => {
    const field = within(canvasElement).getByRole('textbox', { name: 'Name' })
    await userEvent.type(field, ' and more')
    await expect(field).toHaveAttribute('data-own-escape')
    await userEvent.keyboard('{Escape}')
    await expect(field).toHaveValue('Kestrel')
    await expect(field).not.toHaveAttribute('data-own-escape')
    await userEvent.type(field, '{Enter}')
    await expect(args.onRename).not.toHaveBeenCalled()
  },
}

/** Cleared, Enter says it needs a name; focus leaving puts the name back. */
export const NoName: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('textbox', { name: 'Name' })
    await userEvent.clear(field)
    await userEvent.keyboard('{Enter}')
    await expect(c.getByRole('alert')).toHaveTextContent('Give the project a name.')
    await expect(field).toHaveAttribute('aria-invalid', 'true')
    await userEvent.tab()
    await expect(field).toHaveValue('Kestrel')
    await expect(c.queryByRole('alert')).toBeNull()
    await expect(args.onRename).not.toHaveBeenCalled()
  },
}

/** Every state: at rest, a day pointed at, not read yet, new, a change that didn't hold, another ink, and a long name. */
export const AllStates: Story = {
  render: (args) => (
    <States
      size="wide"
      cells={[
        { state: 'rest', node: <Kept {...args} /> },
        { state: 'a day pointed at', node: <Kept {...args} defaultPointed="2026-10-30" /> },
        { state: 'not read yet', node: <Kept {...args} days={null} /> },
        { state: 'new', node: <Kept {...args} since={new Date(2026, 10, 18)} days={DAYS.filter((one) => one.day >= '2026-11-18')} /> },
        { state: 'failed', node: <Kept {...args} error="That project isn’t there any more." /> },
        { state: 'another ink', node: <Kept {...args} ink={ProjectInk.Plum} /> },
        { state: 'long name', node: <Kept {...args} name="Payments platform, refunds and partner webhooks (2026 rewrite)" /> },
      ].map((cell) => ({ ...cell, node: <Page>{cell.node}</Page> }))}
    />
  ),
}
