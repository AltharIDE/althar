import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fireEvent, fn, userEvent, waitFor, within } from 'storybook/test'

import { AutomationCard } from '../../coordinator/AutomationCard/AutomationCard'
import { ModelPick } from '../../composer/ModelPick/ModelPick'
import { REVIEW_RUNS } from '../../fixtures/work/automations'
import { PROJECT } from '../../fixtures/world/kestrel'
import { CODEX } from '../../fixtures/world/models'
import { AutomationRunState } from '../../foundations/vocabulary'
import { States } from '../../storybook/States'
import { type AutomationLimit, AutomationPage, type AutomationPageProps } from './AutomationPage'

const WHEN = [
  { value: 'weekdays', label: 'Every weekday at 9:00' },
  { value: 'daily', label: 'Every day at 9:00' },
]
const ENDS = [
  { value: 'none', label: 'Nothing leaves this Mac' },
  { value: 'review', label: 'Review each new pull request' },
]

const card = (
  <AutomationCard
    name="Morning review"
    project={PROJECT}
    prompt="Review the pull requests opened since yesterday by anyone but me."
    stage="kept"
    when={WHEN}
    whenValue="weekdays"
    onWhenChange={() => {}}
    next="tomorrow at 9:00"
    picker={() => 'Claude Opus 5'}
    ends={ENDS}
    endsValue="review"
    onEndsChange={() => {}}
    onPromptChange={() => {}}
  />
)

/** What it can run on besides a time, each under what it happens to, as the window offers them. */
const pullRequest = (value: string, label: string) => ({ value, label, group: 'Pull requests' })
const EVENTS = [
  pullRequest('pullRequestOpened', 'When a pull request opens'),
  pullRequest('reviewRequested', 'When someone asks for my review'),
  pullRequest('pullRequestPushed', 'When a pull request gets new commits'),
  pullRequest('checksFailed', 'When a pull request’s checks fail'),
  pullRequest('pullRequestConflicted', 'When a pull request has conflicts'),
  pullRequest('pullRequestApproved', 'When a pull request is approved'),
  pullRequest('changesRequested', 'When a reviewer asks for changes'),
  pullRequest('pullRequestCommented', 'When someone comments on a pull request'),
  pullRequest('mentioned', 'When someone mentions me'),
  pullRequest('pullRequestMerged', 'When a pull request merges'),
  pullRequest('pullRequestClosed', 'When a pull request closes unmerged'),
  { value: 'branchPushed', label: 'When the default branch gets new commits', group: 'Default branch' },
  { value: 'branchChecksFailed', label: 'When the default branch’s checks fail', group: 'Default branch' },
  { value: 'issueOpened', label: 'When an issue opens', group: 'Issues' },
  { value: 'issueAssigned', label: 'When an issue is assigned to me', group: 'Issues' },
  { value: 'labelled', label: 'When an issue is labelled…', group: 'Issues', asks: 'label' as const },
]

/** One that runs as each pull request opens, a review of each: what it ends in can still be a task of its own. */
const comingCard = (
  <AutomationCard
    name="Review each pull request"
    project={PROJECT}
    prompt="Review each new pull request: what it changes, what could break, and what it leaves out, such as tests or docs."
    stage="kept"
    when={[...WHEN, ...EVENTS]}
    whenValue="pullRequestOpened"
    onWhenChange={() => {}}
    time={{ days: [1, 2, 3, 4, 5], at: '09:00' }}
    onTimeChange={() => {}}
    onLabelChange={() => {}}
    picker={() => 'Claude Opus 5'}
    ends={ENDS}
    endsValue="review"
    onEndsChange={() => {}}
    onPromptChange={() => {}}
  />
)

const COMING_RUNS = [
  { id: 'p1', state: AutomationRunState.Made, at: 'Today 11:42', words: 'Review #271', opens: true },
  { id: 'p2', state: AutomationRunState.Made, at: 'Today 10:05', words: 'Review #270', opens: true },
  { id: 'p3', state: AutomationRunState.Failed, at: 'Today 9:05', words: 'GitHub refused to list the pull requests', opens: false },
  { id: 'p4', state: AutomationRunState.Made, at: 'Yesterday 16:31', words: 'Review #268', opens: true },
]

/** A prior run couldn't start; its next runs' model is edited independently of that task. */
export const NeedsAttention: Story = {
  args: { onOpenCurrentRun: fn() },
  render: ({ onOpenCurrentRun }) => (
    <Page
      onOpenCurrentRun={onOpenCurrentRun}
      name="Nightly dependency check"
      status="Needs you"
      statusTone="yours"
      tone="yours"
      paused={false}
      review={false}
      card={
        <AutomationCard
          name="Nightly dependency check"
          project={PROJECT}
          prompt="Check the dependencies for new releases and security advisories. Where an update is safe, make it and run the tests; if they pass, open a draft pull request, and say what you left and why."
          stage="kept"
          when={[{ value: 'nightly', label: 'Every night at 2:00' }]}
          whenValue="nightly"
          next="tonight at 2:00"
          onWhenChange={fn()}
          picker={({ owner }) => (
            <ModelPick
              owner={owner}
              model={CODEX}
              variant="field"
              placement="below"
              pinned={[CODEX]}
              effort={null}
              defaultEffort={null}
              onChange={fn()}
              onEffort={fn()}
            />
          )}
          review={{ on: true, onSkip: fn() }}
          ends={[{ value: 'draft', label: 'Open a draft pull request' }]}
          endsValue="draft"
          onEndsChange={fn()}
          onPromptChange={fn()}
        />
      }
      runs={[
        { id: 'blocked', state: AutomationRunState.NeedsYou, at: 'Today 2:00', words: 'Needs you · Nightly dependency check', opens: true },
      ]}
    />
  ),
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Needs you', { exact: true })).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Run now' })).not.toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Open run' }))
    await expect(args.onOpenCurrentRun).toHaveBeenCalled()
  },
}

/** Its limits, as a consumer keeps them. */
function useLimits(review: boolean): readonly AutomationLimit[] {
  const [all, setAll] = useState(true)
  const [posts, setPosts] = useState(false)
  const [scope, setScope] = useState('all')
  const [pushes, setPushes] = useState(false)
  const [stops, setStops] = useState('45')
  return [
    ...(review
      ? [
          {
            id: 'reviewScope',
            kind: 'select' as const,
            title: 'Pull requests to review',
            value: scope,
            options: [
              { value: 'all', label: 'Every pull request' },
              { value: 'requested', label: 'Only those that ask for my review' },
            ],
            onChange: setScope,
          },
          { id: 'newPushes', kind: 'switch' as const, title: 'Review new pushes', on: pushes, onChange: setPushes },
        ]
      : []),
    {
      id: 'all',
      kind: 'switch',
      title: 'Allow everything',
      note: 'No ask stops a run. It never pushes to the default branch, and never merges.',
      on: all,
      onChange: setAll,
    },
    ...(review
      ? [
          {
            id: 'posts',
            kind: 'switch' as const,
            title: 'Post its reviews without asking',
            note: 'Off until you say so on its first review. A pull request from outside the team always waits.',
            on: posts,
            onChange: setPosts,
          },
        ]
      : []),
    {
      id: 'stops',
      kind: 'select',
      title: 'Stops after',
      value: stops,
      options: [
        { value: '15', label: '15 minutes' },
        { value: '45', label: '45 minutes' },
        { value: '90', label: '1½ hours' },
      ],
      onChange: setStops,
    },
    {
      id: 'places',
      kind: 'words',
      title: 'Agent places',
      words: 'One at most, after your own work. If its last run is still going, the next is skipped.',
    },
  ]
}

function Page(props: Partial<AutomationPageProps> & { review?: boolean }) {
  const { review = true, ...rest } = props
  const limits = useLimits(review)
  const [on, setOn] = useState(true)
  const [name, setName] = useState(rest.name ?? 'Morning review')
  return (
    <AutomationPage
      status={on ? 'Runs next tomorrow at 9:00' : 'Paused'}
      statusTone={on ? 'on' : 'off'}
      tone={on ? 'quiet' : 'paused'}
      paused={!on}
      proposed={false}
      on={on}
      onSwitch={setOn}
      onRunNow={fn()}
      onRename={setName}
      onDelete={fn()}
      onBack={fn()}
      card={card}
      limits={limits}
      runs={REVIEW_RUNS}
      onOpenRun={fn()}
      {...rest}
      name={name}
      onNameChange={setName}
    />
  )
}

/** A new one, as a consumer keeps it: its name and prompt typed in, and what it lacks said under its field. */
function NewPage(props: Partial<AutomationPageProps> & { prompt?: string }) {
  const { prompt: start = '', ...rest } = props
  const limits = useLimits(false)
  const [name, setName] = useState(rest.name ?? '')
  const [prompt, setPrompt] = useState(start)
  const [missing, setMissing] = useState(false)
  return (
    <AutomationPage
      making
      status="Off until you turn it on"
      statusTone="off"
      tone="quiet"
      paused={false}
      proposed
      on={false}
      onSave={fn()}
      onTurnOn={fn()}
      check={() => {
        setMissing(prompt.trim() === '')
        return prompt.trim() !== ''
      }}
      onBack={fn()}
      card={
        <AutomationCard
          name={name}
          project={PROJECT}
          prompt={prompt}
          stage="kept"
          writing
          promptMissing={missing}
          onPromptChange={(next) => {
            setPrompt(next)
            if (next.trim() !== '') setMissing(false)
          }}
          when={WHEN}
          whenValue="weekdays"
          onWhenChange={() => {}}
          next="tomorrow at 9:00"
          picker={() => 'Claude Opus 5'}
          ends={ENDS}
          endsValue="none"
          onEndsChange={() => {}}
        />
      }
      limits={limits}
      {...rest}
      name={name}
      onNameChange={setName}
    />
  )
}

const meta = {
  title: 'Screens/AutomationPage',
  component: AutomationPage,
  parameters: { layout: 'fullscreen' },
  decorators: [
    (Story) => (
      <div style={{ background: 'var(--n-2)', height: '100vh' }}>
        <Story />
      </div>
    ),
  ],
  args: {
    name: 'Morning review',
    status: 'Runs next tomorrow at 9:00',
    statusTone: 'on',
    tone: 'quiet',
    paused: false,
    proposed: false,
    on: true,
    onBack: fn(),
    card,
    limits: [],
  },
} satisfies Meta<typeof AutomationPage>
export default meta
type Story = StoryObj<typeof meta>

/** Where it stands and what can be done to it; what it does, its limits, and its runs, each with a task opening it. */
export const On: Story = {
  render: () => <Page />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('heading', { name: 'Morning review' })).toBeInTheDocument()
    await expect(c.getByText('Runs next tomorrow at 9:00')).toBeInTheDocument()
    await expect(c.getByRole('heading', { name: 'What it does' })).toBeInTheDocument()
    await expect(c.getByRole('switch', { name: 'Allow everything' })).toBeChecked()
    await userEvent.click(c.getByRole('switch', { name: 'Post its reviews without asking' }))
    await expect(c.getByRole('switch', { name: 'Post its reviews without asking' })).toBeChecked()
    await expect(c.getByText(/One at most, after your own work/)).toBeInTheDocument()
    // A run with a task opens it; one without is only its line.
    await expect(c.getByRole('button', { name: /Review #264/ })).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: /No new pull requests/ })).toBeNull()
    await userEvent.click(c.getByRole('switch', { name: 'On' }))
    await expect(c.getByText('Paused')).toBeInTheDocument()
  },
}

export const ReviewScope: Story = {
  render: () => <Page />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('combobox', { name: 'Pull requests to review' })
    await expect(field).toHaveTextContent('Every pull request')
    await userEvent.click(field)
    await userEvent.click(await within(document.body).findByRole('option', { name: 'Only those that ask for my review' }))
    await expect(field).toHaveTextContent('Only those that ask for my review')
  },
}

/** Rename in place: Enter keeps it, Escape leaves it, and focus comes back to its name. */
export const Renaming: Story = {
  render: () => <Page />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'More' }))
    await userEvent.click(await within(document.body).findByRole('menuitem', { name: 'Rename' }))
    const field = await c.findByRole('textbox', { name: 'Name' })
    await waitFor(() => expect(field).toHaveFocus())
    await userEvent.clear(field)
    await userEvent.type(field, 'Review of the morning{Enter}')
    await expect(c.getByRole('heading', { name: 'Review of the morning' })).toBeInTheDocument()
    await waitFor(() => expect(c.getByRole('heading', { name: 'Review of the morning' })).toHaveFocus())
    await userEvent.click(c.getByRole('button', { name: 'More' }))
    await userEvent.click(await within(document.body).findByRole('menuitem', { name: 'Rename' }))
    await userEvent.type(await c.findByRole('textbox', { name: 'Name' }), ' again')
    await userEvent.keyboard('{Escape}')
    await expect(c.getByRole('heading', { name: 'Review of the morning' })).toBeInTheDocument()
  },
}

/** Delete asks first. */
export const Deleting: Story = {
  args: { onDelete: fn(), onRename: fn() },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'More' }))
    await userEvent.click(await within(document.body).findByRole('menuitem', { name: 'Delete…' }))
    const dialog = within(await within(document.body).findByRole('dialog', { name: 'Delete Morning review?' }))
    await expect(dialog.getByText('The tasks its runs made stay.')).toBeInTheDocument()
    await userEvent.click(dialog.getByRole('button', { name: 'Cancel' }))
    await expect(args.onDelete).not.toHaveBeenCalled()
    await userEvent.click(c.getByRole('button', { name: 'More' }))
    await userEvent.click(await within(document.body).findByRole('menuitem', { name: 'Delete…' }))
    await userEvent.click(within(await within(document.body).findByRole('dialog')).getByRole('button', { name: 'Delete' }))
    await expect(args.onDelete).toHaveBeenCalled()
  },
}

/** Paused itself: a violet band says why, with Run it now and Turn it back on. */
/** One that ran once is finished: no switch, a check on its chip, and Run again. */
export const Finished: Story = {
  render: () => (
    <Page
      status="Finished"
      statusTone="off"
      tone="quiet"
      paused={false}
      finished
      on={false}
      onSwitch={undefined}
      text={{ runNow: 'Run again' }}
    />
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Finished')).toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Run again' })).toBeInTheDocument()
    await expect(c.queryByRole('switch', { name: 'On' })).toBeNull()
  },
}

export const PausedItself: Story = {
  args: {
    name: 'Sunday end-to-end',
    status: 'Paused itself',
    statusTone: 'yours',
    tone: 'yours',
    paused: true,
    on: false,
    pausedItself: 'Failed three Sundays running: its end-to-end run stops when the Mac sleeps.',
    onRunNow: fn(),
    onSwitch: fn(),
    runs: [],
  },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText('It paused itself.')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Turn it back on' }))
    await expect(args.onSwitch).toHaveBeenCalledWith(true)
    await userEvent.click(c.getByRole('button', { name: 'Run it now' }))
    await expect(args.onRunNow).toHaveBeenCalled()
    await expect(c.getByText('No runs yet.')).toBeInTheDocument()
  },
}

/**
 * On a schedule of a kind a newer Althar has, which this one doesn't know: said so under When, and nothing of what it does
 * changes here, as each change sends the whole of it. Why, and how, said under What it does. Its limits in words, its
 * reviews posting themselves still a switch; run now, turn off and delete as any.
 */
export const ANewerKindOfSchedule: Story = {
  args: { onRunNow: fn(), onSwitch: fn(), onDelete: fn() },
  render: (args) => (
    <AutomationPage
      {...args}
      name="Monthly changelog"
      status="Runs next on 1 Jan at 9:00"
      text={{ doesNote: 'Update this Althar to change it.' }}
      card={
        <AutomationCard
          name="Monthly changelog"
          project={PROJECT}
          prompt="Write up what merged last month as a changelog entry, in our usual voice."
          stage="kept"
          when={[{ value: 'own', label: 'A newer kind of schedule' }]}
          whenValue="own"
          next="on 1 Jan at 9:00"
          picker={() => 'Claude Opus 5'}
          ends={ENDS}
          endsValue="none"
        />
      }
      limits={[
        { id: 'all', kind: 'words', title: 'Allow everything', words: 'On. Never pushes to the default branch or merges.' },
        { id: 'stops', kind: 'words', title: 'Stops after', words: '45 minutes' },
        { id: 'asleep', kind: 'words', title: 'If the Mac is asleep', words: 'Run once when it’s back, if it’s not too late' },
      ]}
      runs={[{ id: 'm1', state: AutomationRunState.Made, at: '1 Dec 9:00', words: 'Changelog for November', opens: true }]}
      onOpenRun={fn()}
    />
  ),
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText('A newer kind of schedule')).toBeInTheDocument()
    await expect(c.getByText('Update this Althar to change it.')).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: /A newer kind of schedule/ })).toBeNull()
    await expect(c.queryByRole('button', { name: 'Edit' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Run now' }))
    await expect(args.onRunNow).toHaveBeenCalled()
  },
}

/** It runs when a pull request opens: its chip a pull request, watching rather than a next time; a review of each, or a task. */
export const WhenAPullRequestOpens: Story = {
  render: () => <Page name="Review each pull request" trigger="pullRequests" status="Watching" card={comingCard} runs={COMING_RUNS} />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Watching')).toBeInTheDocument()
    await expect(c.getByRole('button', { name: /When a pull request opens/ })).toBeInTheDocument()
    await expect(c.getByRole('button', { name: /Review each new pull request/ })).toBeInTheDocument()
  },
}

/** Its When menu: the times, then each event under what it happens to, the labelled one asking for its label. */
export const ChoosingWhen: Story = {
  render: () => <Page name="Review each pull request" trigger="pullRequests" status="Watching" card={comingCard} runs={COMING_RUNS} />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const page = within(document.body)
    await userEvent.click(c.getByRole('button', { name: /When a pull request opens/ }))
    for (const group of ['When it runs', 'Pull requests', 'Default branch', 'Issues'])
      await expect(await page.findByRole('group', { name: group })).toBeInTheDocument()
    await expect(page.getByRole('menuitemradio', { name: 'When a pull request opens' })).toHaveAttribute('aria-checked', 'true')
    await expect(
      within(page.getByRole('group', { name: 'Issues' })).getByRole('menuitem', { name: 'When an issue is labelled…' }),
    ).toBeInTheDocument()
  },
}

/** Saved, not turned on yet: try it once, or turn it on. */
export const Proposed: Story = {
  args: { proposed: true, on: false, status: 'Off until you turn it on', statusTone: 'off', onTryOnce: fn(), onTurnOn: fn(), runs: [] },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('switch', { name: 'On' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Try it once now' }))
    await expect(args.onTryOnce).toHaveBeenCalled()
    await userEvent.click(c.getByRole('button', { name: 'Turn on' }))
    await expect(args.onTurnOn).toHaveBeenCalled()
  },
}

/** A new one, not saved: Save keeps it off, Turn on saves it on. Nothing to try, rename or delete until it is saved; no runs yet to show. */
export const New: Story = {
  render: () => <NewPage name="Weekly polish" prompt="Tidy the changelog, and say what you changed." onSave={fn()} />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('heading', { name: 'Runs' })).toBeNull()
    await expect(c.queryByText('Holds from its next run.')).toBeNull()
    await expect(c.queryByRole('button', { name: 'Try it once now' })).toBeNull()
    await expect(c.queryByRole('switch', { name: 'On' })).toBeNull()
    await expect(c.queryByRole('button', { name: 'More' })).toBeNull()
    await expect(c.getByRole('button', { name: 'Save' })).toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Turn on' })).toBeInTheDocument()
  },
}

/** Save with nothing typed: each field says what it lacks under itself, pointed at by it, and the first of them takes focus; filled in, it goes. */
export const InvalidPrompt: Story = {
  render: () => <NewPage />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const name = c.getByRole('textbox', { name: 'Name' })
    const prompt = c.getByRole('textbox', { name: 'What each run is asked' })
    await userEvent.click(c.getByRole('button', { name: 'Save' }))
    await expect(name).toHaveAttribute('aria-invalid', 'true')
    await expect(name).toHaveAccessibleDescription('Give it a name first')
    await expect(prompt).toHaveAttribute('aria-invalid', 'true')
    await expect(prompt).toHaveAccessibleDescription('Say what each run should do first.')
    await waitFor(() => expect(name).toHaveFocus())
    await userEvent.type(name, 'Weekly polish')
    await expect(c.queryByText('Give it a name first')).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Turn on' }))
    await waitFor(() => expect(prompt).toHaveFocus())
    await expect(c.getByText('Say what each run should do first.')).toBeInTheDocument()
  },
}

/** A long form, scrolled: the bar with the way back, Save and Turn on stays at the top, a line under it as the page passes beneath. */
export const LongFormScrolled: Story = {
  render: () => <NewPage id="automation-page" name="Weekly polish" prompt="Tidy the changelog, and say what you changed." />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const page = canvasElement.querySelector<HTMLElement>('#automation-page')
    const bar = page?.querySelector('[data-scrolled]') ?? null
    await expect(bar).toBeNull()
    if (page !== null) fireEvent.scroll(page, { target: { scrollTop: 10_000 } })
    await waitFor(() => expect(page?.querySelector('[data-scrolled]')).not.toBeNull())
    await expect(c.getByRole('button', { name: 'Turn on' })).toBeVisible()
    await expect(c.getByRole('button', { name: 'Save' })).toBeVisible()
  },
}

/** What went wrong with the last thing asked of it, under its head. */
/** Turning it on failed: it says so under the head, still off, with the switch there to try again. */
export const Failed: Story = {
  args: {
    error: 'Althar couldn’t turn it on. Try again.',
    status: 'Paused',
    statusTone: 'off',
    paused: true,
    on: false,
    onRunNow: fn(),
    onSwitch: fn(),
  },
}

export const AllStates: Story = {
  render: (args) => (
    <States
      size="wide"
      cells={[
        { state: 'on', node: <AutomationPage {...args} runs={REVIEW_RUNS} onOpenRun={() => {}} /> },
        {
          state: 'paused itself',
          node: (
            <AutomationPage
              {...args}
              status="Paused itself"
              statusTone="yours"
              tone="yours"
              paused
              pausedItself="Failed three times in a row."
              onSwitch={() => {}}
            />
          ),
        },
        {
          state: 'proposed',
          node: <AutomationPage {...args} proposed status="Off until you turn it on" statusTone="off" onTurnOn={() => {}} />,
        },
        {
          state: 'new',
          node: (
            <AutomationPage
              {...args}
              name=""
              making
              proposed
              status="Off until you turn it on"
              statusTone="off"
              onSave={() => {}}
              onTurnOn={() => {}}
            />
          ),
        },
        { state: 'busy', node: <AutomationPage {...args} proposed onTurnOn={() => {}} busy /> },
      ]}
    />
  ),
}
