import type { Decorator, Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { PAGE, PHONE_PAGE } from '../../fixtures/thread/pages'
import { PageFrame } from '../PageFrame/PageFrame'
import { PageLine, PagePanel } from './PagePanel'

const VIEWPORTS = [
  { value: 'fit', label: 'Fit the panel' },
  { value: 'desktop', label: 'Desktop', hint: '1440 × 900' },
  { value: 'laptop', label: 'Laptop', hint: '1280 × 800' },
  { value: 'tablet', label: 'Tablet', hint: '820 × 1180' },
  { value: 'phone', label: 'Phone', hint: '390 × 844' },
] as const

type Viewport = (typeof VIEWPORTS)[number]['value']

const meta = {
  title: 'Browser/PagePanel',
  component: PagePanel<Viewport>,
  parameters: { layout: 'fullscreen' },
  args: {
    address: 'localhost:5173/refunds',
    full: 'http://localhost:5173/refunds',
    canBack: true,
    canForward: false,
    onBack: fn(),
    onForward: fn(),
    onReload: fn(),
    onStop: fn(),
    onNavigate: fn(),
    keep: 'until the task is done',
    onChangeKeep: fn(),
    onClear: fn(),
    viewport: 'fit',
    viewports: VIEWPORTS,
    onViewport: fn(),
    onComment: fn(),
    commentKey: '⇧⌘C',
    onOutside: fn(),
    docked: 'beside',
    onDock: fn(),
    onClose: fn(),
    children: <PageFrame still={PAGE} />,
  },
} satisfies Meta<typeof PagePanel<Viewport>>
export default meta
type Story = StoryObj<typeof meta>

/* Where the panel lives: the workbench beside the conversation. */
const beside: Decorator = (Story) => (
  <div style={{ display: 'grid', gridTemplateColumns: '1fr 640px', height: '100vh' }}>
    <div />
    <Story />
  </div>
)

/** A task's run beside its conversation: back, forward, reload, the address in the task's session, Viewport, Comment, out, a tab, Close. */
export const Beside: Story = { decorators: [beside] }

/** Loading: reload becomes stop. */
export const Loading: Story = { args: { loading: true }, decorators: [beside] }

/** Pointing at the page to comment: Comment is pressed. */
export const Pointing: Story = { args: { pointing: true }, decorators: [beside] }

/** At a phone's size, drawn whole in a well; the button says the size. */
export const AtAPhone: Story = {
  args: {
    viewport: 'phone',
    children: <PageFrame page={{ x: 125, y: 16, width: 390 * 0.9, height: 844 * 0.9 }} still={PHONE_PAGE} />,
  },
  decorators: [beside],
}

/** Viewport, opened: the panel's own size, or a desktop's, a laptop's, a tablet's or a phone's. */
export const ViewportMenu: Story = {
  decorators: [beside],
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Viewport' }))
    const body = within(canvasElement.ownerDocument.body)
    await expect(await body.findByRole('menuitemradio', { name: /Phone/ })).toBeInTheDocument()
  },
}
export const ViewportMenuDark: Story = { ...ViewportMenu, globals: { theme: 'dark' } }

/** The page's session, on request: what it is kept apart from, how long its cookies stay, with Change, and what it never gets. */
export const Session: Story = {
  decorators: [beside],
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Its own session' }))
    const body = within(canvasElement.ownerDocument.body)
    await expect(await body.findByText('Cookies kept until the task is done.')).toBeInTheDocument()
  },
}
export const SessionDark: Story = { ...Session, globals: { theme: 'dark' } }

/** A sign-in sent to the person's browser, said under the bar. */
export const SignInOutside: Story = {
  args: {
    address: 'althar.ai/changelog',
    full: 'https://althar.ai/changelog',
    line: <PageLine icon="external">Linear’s sign-in opened in your browser.</PageLine>,
  },
  decorators: [beside],
}

/** A permission the page asked for, refused, with a way to the person's browser. */
export const PermissionRefused: Story = {
  args: {
    line: (
      <PageLine icon="session" action={{ label: 'Open in your browser', onAction: fn() }} onDismiss={fn()}>
        localhost:5173 asked for the camera, which pages here don’t get.
      </PageLine>
    ),
  },
  decorators: [beside],
}

/** A run on a worker, beside its conversation: the bar says where it answers there, its port by the worker's name. */
export const RunOnAWorker: Story = {
  args: { address: 'hermes-box:5173/refunds', full: 'http://127.0.0.1:52011/refunds' },
  decorators: [beside],
}
export const RunOnAWorkerDark: Story = { ...RunOnAWorker, globals: { theme: 'dark' } }

/** That run, once it stopped: said under the bar, with Run again. */
export const RunOnAWorkerStopped: Story = {
  args: {
    address: 'hermes-box:5173/refunds',
    full: 'http://127.0.0.1:52011/refunds',
    line: (
      <PageLine icon="stop" action={{ label: 'Run again', onAction: fn() }}>
        This run has stopped, so hermes-box:5173 doesn’t answer.
      </PageLine>
    ),
  },
  decorators: [beside],
}
export const RunOnAWorkerStoppedDark: Story = { ...RunOnAWorkerStopped, globals: { theme: 'dark' } }

/** A task's run on this computer, a prototype's, once it stopped, as every run does when Althar restarts: said under the bar, with Run again. */
export const RunStopped: Story = {
  args: {
    address: 'localhost:5173/lab?direction=b',
    full: 'http://localhost:5173/lab?direction=b',
    line: (
      <PageLine icon="stop" action={{ label: 'Run again', onAction: fn() }}>
        This run has stopped, so localhost:5173 doesn’t answer.
      </PageLine>
    ),
  },
  decorators: [beside],
}
export const RunStoppedDark: Story = { ...RunStopped, globals: { theme: 'dark' } }

/** Run again pressed, or the lead's link to it: said at once, until the run answers and the page goes on to it, where it was. */
export const RunStarting: Story = {
  args: {
    ...RunStopped.args,
    line: <PageLine icon="reload">Starting the run again…</PageLine>,
  },
  decorators: [beside],
}
export const RunStartingDark: Story = { ...RunStarting, globals: { theme: 'dark' } }

/** It ended before it answered, or was refused: Althar can't bring it back alone, so the lead is asked to, in the person's words. */
export const RunNotStarted: Story = {
  args: {
    ...RunStopped.args,
    line: (
      <PageLine icon="stop" action={{ label: 'Ask the lead to start it', onAction: fn() }} onDismiss={fn()}>
        The run didn’t start again.
      </PageLine>
    ),
  },
  decorators: [beside],
}
export const RunNotStartedDark: Story = { ...RunNotStarted, globals: { theme: 'dark' } }

/** A page on this computer that no run of the task answered at, as one its lead served itself: Reload, or ask the lead to start it. */
export const LocalNotAnswering: Story = {
  args: {
    address: 'localhost:3000',
    full: 'http://localhost:3000/',
    line: (
      <PageLine
        icon="offline"
        action={[
          { label: 'Reload', onAction: fn() },
          { label: 'Ask the lead to start it', onAction: fn() },
        ]}
        onDismiss={fn()}
      >
        localhost:3000 didn’t answer.
      </PageLine>
    ),
  },
  decorators: [beside],
}
export const LocalNotAnsweringDark: Story = { ...LocalNotAnswering, globals: { theme: 'dark' } }

/** The lead acting on the page: who, and that the person's own press in the page stops it. No way to dismiss it: it goes when the lead is done. */
export const LeadAtWork: Story = {
  args: {
    line: <PageLine icon="agents">The lead is at work on this page. A click or key press from you stops the lead.</PageLine>,
  },
  decorators: [beside],
}

/** In a tab of its own, with the way back beside the conversation. */
export const InATab: Story = { args: { docked: 'tab' }, decorators: [(Story) => <div style={{ height: '100vh' }}>{Story()}</div>] }

/** A narrow panel: Comment keeps its glyph alone. */
export const Narrow: Story = {
  decorators: [
    (Story) => (
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 420px', height: '100vh' }}>
        <div />
        <Story />
      </div>
    ),
  ],
}
