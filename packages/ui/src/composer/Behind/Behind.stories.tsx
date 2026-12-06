import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import { Brand } from '../../foundations/brands/brands'
import { Composer } from '../Composer/Composer'
import type { RunningProcess } from '../Running/Running'
import { Behind, type BehindHolder, type BehindProps, type ListenSource } from './Behind'

const SITE: RunningProcess = {
  id: 'site',
  name: 'Site dev server',
  command: 'cd /Users/balazs/Charrette/althar/site/althar && node_modules/.bin/vp dev --config ../../a/vite.config.ts 2>&1 | tail -20',
  label: 'vp dev',
  url: 'localhost:5173',
  since: '41m',
}
const STORYBOOK: RunningProcess = {
  id: 'sb',
  name: 'Storybook',
  command: 'bun run storybook --port 6116',
  url: 'localhost:6116',
  since: '22m',
}
const WATCH: RunningProcess = { id: 'watch', name: 'Type check, watching', command: 'bunx tsc --noEmit --watch', since: '18m' }
const TESTS: RunningProcess = { id: 'tests', name: 'Site tests', command: 'bun run test', since: '9m ago', exited: 1 }
/** What ran and finished well: a build, a type check, a lint. */
const FINISHED: readonly RunningProcess[] = ['Build the site', 'Type check', 'Lint'].map((name, at) => ({
  id: `done-${at}`,
  name,
  command: `bun run ${name.toLowerCase().replaceAll(' ', '-')}`,
  since: `${30 - at * 4}m ago`,
  exited: 0,
}))

const PR: ListenSource = {
  id: 'pr',
  mark: Brand.GitHub,
  label: 'PR #317',
  where: 'charrette/althar',
  what: 'review comments and checks',
  last: '4m',
}
const PR2: ListenSource = { ...PR, id: 'pr2', label: 'PR #321', last: undefined }

/** The screenshot's: six tasks hold the places, one only by a server it left running. */
const HOLDERS: readonly BehindHolder[] = [
  { id: 't1', title: 'Plan usage (#218): every agent, steer work, and prototypes' },
  { id: 't2', title: 'Rules: read quoted heredocs as text; say Althar refused' },
  { id: 't3', title: 'Lead sandbox: known commands and hosts allowed up front' },
  { id: 't4', title: 'Dark mode: a warm dark theme and Light/Dark/Match the Mac', keptBy: ['Dark mode preview'], stoppable: true },
  { id: 't5', title: 'Clean up finished tasks’ folders' },
  { id: 't6', title: 'Automations: a tab, cards, and their own page' },
]
const WAIT = { place: '2nd in Up next', holders: HOLDERS }

/** On a composer's edge, where it floats, at a width: it narrows with the composer. */
const Edge = ({ width = 640, ...props }: BehindProps & { readonly width?: number }) => (
  <div style={{ width, paddingTop: 640 }}>
    <Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Tell the lead" above={<Behind {...props} />} />
  </div>
)

const meta = {
  title: 'Composer/Behind',
  component: Behind,
  args: { onStop: fn(), onDismiss: fn(), onOutput: fn(), onOpenUrl: fn(), onStopHeld: fn(), onFront: fn(), onStopListening: fn() },
  render: (args) => <Edge {...args} />,
} satisfies Meta<typeof Behind>
export default meta
type Story = StoryObj<typeof meta>

/** Waiting in Up next: why, in a few words; who holds the places opens from it. */
export const Waiting: Story = {
  args: { wait: WAIT, processes: [SITE, ...FINISHED], sources: [PR] },
  play: async ({ canvasElement, args }) => {
    const chip = within(canvasElement).getByRole('button', { name: /^Waiting for a place, 2nd in Up next/ })
    // Every task's title isn't on the chip; what finished well isn't counted.
    await expect(chip).not.toHaveTextContent('Plan usage')
    await expect(chip).not.toHaveTextContent('finished')
    await userEvent.click(chip)
    const page = within(document.body)
    await expect(await page.findByText('Dark mode preview left running')).toBeVisible()
    await userEvent.click(
      page.getByRole('button', { name: 'Stop what Dark mode: a warm dark theme and Light/Dark/Match the Mac left running' }),
    )
    await expect(args.onStopHeld).toHaveBeenCalledWith('t4')
    await userEvent.click(page.getByRole('button', { name: 'Move to the front of the line' }))
    await expect(args.onFront).toHaveBeenCalled()
  },
}
/**
 * Held back while the computer lets fewer agents work than the number: it says so and until when, with whatever is free
 * it starts anyway, and who is at work meanwhile.
 */
export const HeldBack: Story = {
  args: {
    wait: { place: 'First in Up next', held: 'until memory frees up', holders: HOLDERS.slice(0, 1) },
    onFront: undefined,
    onStartAnyway: fn(),
  },
  play: async ({ canvasElement, args }) => {
    const chip = within(canvasElement).getByRole('button', { name: /^Held back, until memory frees up, First in Up next/ })
    await expect(chip).toHaveTextContent('Held back')
    await userEvent.click(chip)
    const page = within(document.body)
    await expect(await page.findByText('Until memory frees up')).toBeVisible()
    await userEvent.click(page.getByRole('button', { name: 'Start anyway' }))
    await expect(args.onStartAnyway).toHaveBeenCalled()
  },
}
/** Next in line, with nothing running and no pull request: the wait alone. */
export const OnlyWaiting: Story = { args: { wait: { place: 'Next in Up next', holders: HOLDERS.slice(0, 2) }, onFront: undefined } }
/** Every place held only by a server its task left running: each can be stopped from here. */
export const HeldByServers: Story = {
  args: {
    wait: { place: '2nd in Up next', holders: HOLDERS.map((holder) => ({ ...holder, keptBy: ['Preview server'], stoppable: true })) },
    defaultOpen: true,
  },
}

/** At work, with a server it left running and the pull request it listens to. */
export const Running: Story = {
  args: { processes: [SITE, ...FINISHED], sources: [PR] },
  play: async ({ canvasElement, args }) => {
    const chip = within(canvasElement).getByRole('button', { name: 'Site dev server, localhost:5173 · Listening to PR #317' })
    await userEvent.click(chip)
    const page = within(document.body)
    // What finished well folds away under a line, to show or clear.
    await expect(page.queryByText('Build the site')).toBeNull()
    await userEvent.click(await page.findByRole('button', { name: '3 finished · Show' }))
    await expect(page.getByText('Build the site')).toBeVisible()
    await userEvent.click(page.getByRole('button', { name: 'Clear them' }))
    await expect(args.onDismiss).toHaveBeenCalledTimes(3)
    await userEvent.click(page.getByRole('button', { name: 'Stop Site dev server' }))
    await expect(args.onStop).toHaveBeenCalledWith('site')
    await userEvent.click(page.getByRole('button', { name: 'Stop listening to PR #317' }))
    await expect(args.onStopListening).toHaveBeenCalledWith('pr')
  },
}
/** A run of Althar's own, with no agent at work: its name, its address, how long it has been up, and Stop. */
export const ARun: Story = {
  args: {
    processes: [
      { id: 'run:proc_1', name: 'Marketing site', command: 'bun run dev', url: 'localhost:5320', since: '18h 37m', output: false },
    ],
  },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Marketing site, localhost:5320' }))
    const page = within(document.body)
    await expect(page.getByText('18h 37m')).toBeVisible()
    await expect(page.queryByRole('button', { name: /Show the output/ })).toBeNull()
    await userEvent.click(page.getByRole('button', { name: 'Stop Marketing site' }))
    await expect(args.onStop).toHaveBeenCalledWith('run:proc_1')
  },
}
/** A run on a worker: where it answers there, its port by the worker's name, and the worker it runs on. */
export const ARunOnAWorker: Story = {
  args: {
    processes: [
      {
        id: 'run:proc_1',
        name: 'Worker row prototype',
        command: 'bun run dev',
        url: 'hermes-box:5173',
        on: 'hermes-box',
        since: '12m',
        output: false,
      },
    ],
  },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Worker row prototype, hermes-box:5173' }))
    await expect(within(document.body).getByText('hermes-box:5173')).toBeVisible()
  },
}
export const ARunOnAWorkerDark: Story = { ...ARunOnAWorker, globals: { theme: 'dark' } }
/** What its lead left running and a run, in one list, drawn the same. */
export const ALeadProcessAndARun: Story = {
  args: {
    processes: [
      STORYBOOK,
      { id: 'run:proc_1', name: 'Marketing site', command: 'bun run dev', url: 'localhost:5320', since: '18h 37m', output: false },
    ],
  },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: /2 running/ }))
    const page = within(document.body)
    await expect(page.getByRole('button', { name: 'Stop Storybook' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Stop Marketing site' })).toBeVisible()
  },
}
/** Several running, two pull requests, a failed exit, and waiting: still one chip, one popover. */
export const Several: Story = {
  args: { wait: WAIT, processes: [SITE, STORYBOOK, WATCH, TESTS, ...FINISHED], sources: [PR, PR2] },
  play: async ({ canvasElement }) => {
    const chip = within(canvasElement).getByRole('button', { name: /3 running, 1 failed · Listening to 2 sources$/ })
    await expect(chip).toHaveTextContent('3 running')
  },
}
/** Nothing runs any more, and one failed: it is named, in red. */
export const OnlyFailed: Story = {
  args: { processes: [TESTS, ...FINISHED] },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('button', { name: 'Site tests exited 1' })).toHaveTextContent('Site tests exited 1')
  },
}
/** Everything finished well, and nothing else to say: a quiet count, which opens what finished, to read or clear. */
export const AllFinished: Story = {
  args: { processes: FINISHED },
  play: async ({ canvasElement, args }) => {
    const chip = within(canvasElement).getByRole('button', { name: '3 finished' })
    await userEvent.click(chip)
    const page = within(document.body)
    // Nothing else to show, so nothing is folded.
    await expect(await page.findByText('Build the site')).toBeVisible()
    await expect(page.queryByRole('button', { name: /· Show$/ })).toBeNull()
    await userEvent.click(page.getByRole('button', { name: 'Show the output of Build the site' }))
    await expect(args.onOutput).toHaveBeenCalledWith('done-0')
    await userEvent.click(page.getByRole('button', { name: 'Clear them' }))
    await expect(args.onDismiss).toHaveBeenCalledTimes(3)
  },
}
/** What finished well, beside a pull request: not counted on the chip. */
export const FinishedBesideAPullRequest: Story = {
  args: { processes: FINISHED, sources: [PR] },
  play: async ({ canvasElement }) => {
    const chip = within(canvasElement).getByRole('button', { name: 'Listening to PR #317' })
    await expect(chip).not.toHaveTextContent('finished')
  },
}
/** A long name and address give way; the pull request keeps its label. */
export const LongNames: Story = {
  args: {
    processes: [
      {
        ...SITE,
        name: 'Marketing site’s preview server, with the bento animations and the new pricing page',
        url: 'althar-landing-preview.localhost:51730/features/bento',
      },
    ],
    sources: [{ ...PR, where: 'charrette-studio/althar-marketing-site-and-documentation' }],
  },
}
/** A narrow window: where it stands and where it answers go. */
export const Narrow: Story = {
  args: { wait: WAIT, processes: [SITE, STORYBOOK, TESTS], sources: [PR, PR2] },
  render: (args) => <Edge {...args} width={440} />,
}
/** Narrower still: the wait in words, the rest by its glyphs, the whole on hover and to a screen reader. */
export const Narrowest: Story = {
  args: { wait: WAIT, processes: [SITE, STORYBOOK, TESTS], sources: [PR, PR2] },
  render: (args) => <Edge {...args} width={320} />,
}
const LONG_ARRIVAL = 'margaret-hamilton-at-charrette-studio commented on PR #317: the chip overlaps the composer at narrow widths'
/** A long arrival, alone, in a narrow window: it shortens inside the chip. */
export const HeardLongNarrow: Story = {
  args: { sources: [PR], heard: { key: 1, text: LONG_ARRIVAL }, arrivalFor: Number.POSITIVE_INFINITY },
  render: (args) => <Edge {...args} width={320} />,
  play: async ({ canvasElement }) => {
    const chip = within(canvasElement).getByRole('button', { name: 'Listening to PR #317' })
    await waitFor(() => expect(chip).toHaveTextContent('margaret-hamilton'))
    // It never runs past the chip, nor the chip past the composer.
    await expect(chip.scrollWidth).toBeLessThanOrEqual(chip.clientWidth)
    await expect(chip.getBoundingClientRect().right).toBeLessThanOrEqual(canvasElement.querySelector('form')!.getBoundingClientRect().right)
  },
}
/** A long arrival beside the wait, at 440: the wait keeps its words, the arrival shortens. */
export const HeardLongBesideWait: Story = {
  args: { wait: WAIT, sources: [PR], heard: { key: 1, text: LONG_ARRIVAL }, arrivalFor: Number.POSITIVE_INFINITY },
  render: (args) => <Edge {...args} width={440} />,
  play: async ({ canvasElement }) => {
    const chip = within(canvasElement).getByRole('button', { name: /^Waiting for a place/ })
    await waitFor(() => expect(chip).toHaveTextContent('margaret-hamilton'))
    await expect(chip).toHaveTextContent('Waiting for a place')
    await expect(chip.scrollWidth).toBeLessThanOrEqual(chip.clientWidth)
  },
}
/** Something arrives: the source's part says it for a moment, and so does a screen reader. */
export const Heard: Story = {
  args: { processes: [SITE], sources: [PR], arrivalFor: Number.POSITIVE_INFINITY },
  render: function Render(args) {
    const [heard, setHeard] = useState<BehindProps['heard']>(null)
    return (
      <>
        <button type="button" onClick={() => setHeard({ key: 1, text: 'dana commented on PR #317' })}>
          Arrive
        </button>
        <Edge {...args} heard={heard} />
      </>
    )
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Arrive' }))
    await waitFor(() => expect(c.getAllByText('dana commented on PR #317')).toHaveLength(2))
  },
}
