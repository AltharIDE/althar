import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { ModelBrowser } from '../../composer/ModelBrowser/ModelBrowser'
import { MODEL_LIST, model, RUNTIMES, useModelPrefs } from '../../fixtures/world/models'
import { STUCK } from '../../fixtures/thread/stuck'
import type { ModelInfo } from '../../primitives/Model/Model'
import { Code } from '../../primitives/Code/Code'
import { States, statesOn } from '../../storybook/States'
import { ThreadFrame } from '../../storybook/ThreadFrame'
import { Stuck, type StuckProps } from './Stuck'

/** What the consumer is told when the step is handed on. */
const handedOn = fn()

/**
 * The consumer's wiring: the best bet first, then the pinned models, and
 * every model in the browser, where picking one hands it the step too. The
 * model that failed, Opus 5, isn't offered, nor any of an agent signed out.
 */
function HandingOn({ away, ...props }: StuckProps & { away?: string }) {
  const [browsing, setBrowsing] = useState<((picked: ModelInfo) => void) | null>(null)
  const prefs = useModelPrefs(['claude-opus-5', 'gpt-5.2-codex', 'claude-sonnet-5', 'gemini-3-pro', 'kimi-k2'])
  const offers = (each: ModelInfo) => each.id !== 'claude-opus-5' && each.runtime !== away
  const offered = MODEL_LIST.filter(offers)
  const best = model('gpt-5.2-codex')
  const models = [best, ...prefs.pinned.filter((each) => each.id !== best.id && offers(each))]
  return (
    <>
      <Stuck {...props} handOn={{ models, onHandOn: handedOn, onBrowse: (handTo) => setBrowsing(() => handTo), count: offered.length }} />
      {browsing && (
        <ModelBrowser
          models={offered}
          runtimes={RUNTIMES}
          value=""
          pins={prefs.pins}
          defaultEffort={prefs.defaultEffort}
          onTogglePin={prefs.togglePin}
          onSetDefaultEffort={prefs.setDefaultEffort}
          onClose={() => setBrowsing(null)}
          onPick={(id) => {
            setBrowsing(null)
            browsing(model(id))
          }}
        />
      )}
    </>
  )
}

const meta = {
  title: 'Thread/Stuck',
  component: Stuck,
  args: { ...STUCK, onTell: fn(), onAbandon: fn(), onUndo: fn() },
  render: (args) => <HandingOn {...args} />,
  decorators: [(Story, { parameters }) => (parameters.pseudo ? Story() : <ThreadFrame>{Story()}</ThreadFrame>)],
} satisfies Meta<typeof Stuck>
export default meta
type Story = StoryObj<typeof meta>

/** What it tried, why it thinks it keeps failing, and the output; then what you can do. */
export const Default: Story = {}
/** Nothing else to hand the step to: only telling the lead, or abandoning. */
export const NoOtherAgent: Story = { render: (args) => <Stuck {...args} /> }
/** Without the lead's read or the output: what it tried is always there. */
export const Bare: Story = { args: { read: undefined, output: undefined } }
/** It came straight to you, as when the agent couldn't start: nothing was tried, so the step alone heads it. */
export const NothingTried: Story = {
  args: { tried: [], read: undefined, output: undefined, what: "Codex couldn't start. It isn't signed in." },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByText('What it tried')).toBeNull()
    await expect(c.queryByText(/after 0 tries/)).toBeNull()
  },
}

/**
 * Its agent's service kept failing, though Althar waited longer between each
 * try: nothing was wrong with the work, so Try again is the way on, first.
 */
export const ServiceKeptFailing: Story = {
  args: {
    step: 'Implement',
    what: "Anthropic's service kept failing: API Error: 500 Internal server error. This is a server-side issue, usually temporary — try again in a moment. Try again, or continue with another model.",
    tried: [{ id: 'waited', what: 'Tried again 3 times, waiting longer each time', result: 'it failed each time' }],
    tries: 3,
    read: undefined,
    output: undefined,
    onTell: undefined,
    onAgain: fn(),
    primary: 'again',
  },
  play: async ({ canvasElement }) => {
    const [first] = within(canvasElement).getAllByRole('button')
    await expect(first).toHaveAccessibleName('Try again')
    // One line for all its tries, and the corner counts them all.
    await expect(within(canvasElement).getByText('Implement, after 3 tries')).toBeInTheDocument()
  },
}

/**
 * Its agent is signed out: signing in again, in Settings, puts it right, so
 * it is the card's own button, first. It doesn't answer the card; Try again
 * does, once the agent is signed in.
 */
export const SignedOut: Story = {
  args: {
    step: 'Implement',
    what: 'Claude Code is signed out.',
    tried: [],
    read: undefined,
    output: undefined,
    onTell: undefined,
    onAgain: fn(),
    primary: 'again',
    fix: { label: 'Sign in again', onFix: fn() },
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const [first] = c.getAllByRole('button')
    await expect(first).toHaveAccessibleName('Sign in again')
    await userEvent.click(c.getByRole('button', { name: 'Sign in again' }))
    await expect(args.fix?.onFix).toHaveBeenCalled()
    // Still waiting on the person: signing in elsewhere answers nothing, and Try again stays.
    await expect(c.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  },
}

/**
 * One provider within its agent refused its sign-in, not the agent: the card names the provider and the model, and the agent's
 * own words stay under it where they say more than the card does (the app leaves out a bare "Authentication required").
 * Signing in to that provider is the card's own button.
 */
export const ProviderRefused: Story = {
  args: {
    step: 'Review',
    what: 'OpenCode Go refused the sign-in for DeepSeek V4.1 Flash.',
    said: 'deepseek: the API key expired on 12 November',
    tried: [],
    read: undefined,
    output: undefined,
    // A review: it can't be told anything, and goes on with another model, again, or without.
    onTell: undefined,
    onAgain: fn(),
    onReport: fn(),
    primary: 'again',
    fix: { label: 'Sign in to OpenCode Go', onFix: fn() },
    text: {
      again: 'Review again',
      retry: 'Review with another model',
      retryLabel: 'Review with',
      abandon: 'Skip the review',
    },
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('deepseek: the API key expired on 12 November')).toBeInTheDocument()
    const [first] = c.getAllByRole('button')
    await expect(first).toHaveAccessibleName('Sign in to OpenCode Go')
    await userEvent.click(first!)
    await expect(args.fix?.onFix).toHaveBeenCalled()
  },
}

export const TryingAgain: Story = {
  args: ServiceKeptFailing.args,
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Try again' }))
    await expect(args.onAgain).toHaveBeenCalled()
    await expect(document.activeElement).toHaveTextContent('Trying again')
  },
}

export const TellingTheLead: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Tell the lead' }))
    await userEvent.type(
      c.getByRole('textbox', { name: 'What should it do instead?' }),
      'Skip pre-1184 refunds in this test; KES-231 covers them.',
    )
    await userEvent.click(c.getByRole('button', { name: 'Send to the lead' }))
    await expect(args.onTell).toHaveBeenCalledWith('Skip pre-1184 refunds in this test; KES-231 covers them.')
    await expect(document.activeElement).toHaveTextContent('Told the lead')
    await userEvent.click(c.getByRole('button', { name: 'Undo' }))
    await expect(c.getByRole('button', { name: 'Tell the lead' })).toBeInTheDocument()
  },
}

/** Another model takes the step over: picked in the menu, it has it at once. */
export const HandingToAnother: Story = {
  play: async ({ canvasElement }) => {
    handedOn.mockClear()
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Continue with another model' }))
    const menu = within(await within(document.body).findByRole('menu', { name: 'Continue with' }))
    await userEvent.click(menu.getByRole('menuitem', { name: /Sonnet 5/ }))
    await expect(handedOn).toHaveBeenCalledWith(model('claude-sonnet-5'))
    await expect(document.activeElement).toHaveTextContent('Continuing with Sonnet 5')
  },
}

/** A model that isn't pinned, picked among all of them, has the step at once too. */
export const FromAllModels: Story = {
  play: async ({ canvasElement }) => {
    handedOn.mockClear()
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Continue with another model' }))
    const page = within(document.body)
    await userEvent.click(await page.findByRole('menuitem', { name: /All models/ }))
    await userEvent.click(await within(await page.findByRole('dialog')).findByRole('button', { name: 'Use Kimi K2' }))
    await expect(handedOn).toHaveBeenCalledWith(model('kimi-k2'))
    await expect(await c.findByText('Continuing with Kimi K2')).toBeInTheDocument()
  },
}

/**
 * A review whose agent is signed out, its menu of models open: the best bet,
 * another maker's, first, then the pinned ones, then all of them. None of
 * the agent signed out is there.
 */
export const ModelMenuOpen: Story = {
  args: {
    ...ProviderRefused.args,
    what: 'Claude Code is signed out.',
    said: undefined,
    fix: { label: 'Sign in again', onFix: fn() },
  },
  render: (args) => <HandingOn {...args} away="claude-code" />,
  decorators: [
    (Story) => (
      <div style={{ paddingBottom: 220 }}>
        <Story />
      </div>
    ),
  ],
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Review with another model' }))
    const menu = within(await within(document.body).findByRole('menu', { name: 'Review with' }))
    await expect(menu.queryByRole('menuitem', { name: /Opus 5|Sonnet 5/ })).toBeNull()
    await expect(menu.getAllByRole('menuitem')[0]).toHaveTextContent('Codex')
    await expect(menu.getByRole('menuitem', { name: /All models/ })).toBeInTheDocument()
  },
}

export const Abandoning: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Tell the lead' }))
    await userEvent.click(c.getByRole('button', { name: 'Cancel' }))
    await userEvent.click(c.getByRole('button', { name: 'Abandon this step' }))
    await expect(args.onAbandon).toHaveBeenCalledOnce()
    await expect(document.activeElement).toHaveTextContent('Abandoned')
  },
}

/** A step Althar does itself, such as opening the pull request: tried again as it was, or gone on without. */
export const OneAltharDoes: Story = {
  render: (args) => <Stuck {...args} />,
  args: {
    step: 'Pull request',
    tried: [],
    read: undefined,
    output: undefined,
    onTell: undefined,
    onAgain: fn(),
    what: 'Althar couldn’t push the branch: the host said the token can’t write to kestrel/api.',
    text: { abandon: 'Go on without it' },
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('button', { name: 'Tell the lead' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Try again' }))
    await expect(args.onAgain).toHaveBeenCalledOnce()
    await expect(document.activeElement).toHaveTextContent('Trying again')
  },
}

/**
 * An agent out of usage, which said no reset: telling it anything would hit
 * the same limit, so handing the step on comes first, then trying it again
 * once it is back.
 */
export const OutOfUsage: Story = {
  args: {
    tried: [],
    read: undefined,
    output: undefined,
    onTell: undefined,
    onAgain: fn(),
    primary: 'retry',
    what: 'Codex is out of usage.',
    text: { again: 'Try Codex again' },
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('button', { name: 'Tell the lead' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Try Codex again' }))
    await expect(args.onAgain).toHaveBeenCalledOnce()
  },
}

/** Report this, quiet at the end of its answers: it opens Report a problem with this task. */
export const Reporting: Story = {
  args: { onReport: fn() },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Report this' }))
    await expect(args.onReport).toHaveBeenCalledOnce()
    // It answers nothing: the step still waits.
    await expect(c.getByRole('button', { name: 'Tell the lead' })).toBeInTheDocument()
  },
}

/*
 * Each reason a step stops, as the app asks about it: only the ways on that
 * fit what went wrong, the way to take first. The lead is told what to do
 * only where its own work went wrong; where Althar, the service or the
 * session failed, the step starts again on its agent.
 */

/** A card as the app shows one: nothing of the lead's read or the output, Report this at its end. */
const asked = { tried: [], read: undefined, output: undefined, onTell: undefined, onAgain: undefined, onReport: fn() }

/** The card offers these buttons, in this order, the first the way to take. */
const offers =
  (...names: string[]) =>
  async ({ canvasElement }: { canvasElement: HTMLElement }) =>
    expect(
      within(canvasElement)
        .getAllByRole('button')
        .map((button) => button.textContent),
    ).toEqual([...names, 'Report this'])

/** Althar crashed on the step twice in a row: nothing to tell the lead, which was cut off, so its agent starts again, first. */
export const Restarted: Story = {
  args: {
    ...asked,
    step: 'Implement',
    what: 'Althar stopped unexpectedly twice while this step ran.',
    onAgain: fn(),
    primary: 'again',
    text: { again: 'Start Claude Code again', tryingAgain: 'Starting Claude Code again' },
  },
  play: offers('Start Claude Code again', 'Continue with another model', 'Abandon this step'),
}

/** Its agent's session closed under it: started again, first. */
export const SessionEnded: Story = {
  args: { ...Restarted.args, what: 'Claude Code closed before finishing the step.' },
  play: offers('Start Claude Code again', 'Continue with another model', 'Abandon this step'),
}

/** A review whose turn was stopped, by whoever stopped it, never the person but where they did: reviewed again, first. */
export const ReviewStopped: Story = {
  args: {
    ...asked,
    step: 'Review',
    what: 'Its turn was stopped with stop_task, by the coordinator or a lead. It waits for you to start it again.',
    onTell: undefined,
    onAgain: fn(),
    primary: 'again',
    text: { again: 'Review again', retry: 'Review with another model', retryLabel: 'Review with', abandon: 'Skip the review' },
  },
  play: offers('Review again', 'Review with another model', 'Skip the review'),
}

/** Its agent couldn't start: tried again, first, or handed on. */
export const FailedToStart: Story = {
  args: { ...asked, step: 'Implement', what: "Codex couldn't start. It exited with code 1.", onAgain: fn(), primary: 'again' },
  play: offers('Try again', 'Continue with another model', 'Abandon this step'),
}

/**
 * Why its agent couldn't start, in one plain line (DEV-196). Not installed, and a sign-in that ended, are cards of their own,
 * each with the fix that puts it right in Settings; its servers out of reach, or else the agent's own first error line, say
 * so after "couldn't start".
 */
export const WhyItCouldntStart: Story = {
  render: (args) => (
    <States
      size="thread"
      cells={[
        {
          state: 'not installed',
          node: (
            <HandingOn
              {...args}
              {...FailedToStart.args}
              what="Codex isn't installed, or isn't on this Mac's PATH."
              fix={{ label: 'Install', onFix: fn() }}
            />
          ),
        },
        {
          state: 'sign-in ended',
          node: <HandingOn {...args} {...SignedOut.args} what="Claude Code's sign-in has ended." />,
        },
        {
          state: 'network unreachable',
          node: (
            <HandingOn
              {...args}
              {...FailedToStart.args}
              what="Claude Code couldn't start. Its servers can't be reached. Check this Mac's connection, then try again."
            />
          ),
        },
        {
          state: 'its own first error line',
          node: (
            <HandingOn
              {...args}
              {...FailedToStart.args}
              what={`Codex couldn't start. The agent stopped: Error: invalid config at ~/.codex/config.toml: line 4: unknown key "modle".`}
            />
          ),
        },
        {
          state: 'version mismatch, Althar’s copy',
          node: (
            <HandingOn
              {...args}
              {...FailedToStart.args}
              what="Claude Code couldn't start. Its program and what drives it are different versions: Claude Code process exited with code 1. stderr: error: unknown option '--initialize-fields=settings'. Reinstall Althar (in a checkout of Althar, run bun install), then try again."
            />
          ),
        },
        {
          state: 'version mismatch, the person’s own',
          node: (
            <HandingOn
              {...args}
              {...FailedToStart.args}
              what="Kimi Code couldn't start. Its program and what drives it are different versions: Error: No such command 'acp'. Update it, then try again."
            />
          ),
        },
        {
          state: 'a part missing',
          node: (
            <HandingOn
              {...args}
              {...FailedToStart.args}
              what="Claude Code couldn't start. A part of it is missing: Claude Code's own program for this computer (@anthropic-ai/claude-agent-sdk-darwin-arm64 0.3.330) is missing. Reinstall Althar (in a checkout of Althar, run bun install), then try again."
            />
          ),
        },
        {
          state: 'no reason given',
          node: (
            <HandingOn
              {...args}
              {...FailedToStart.args}
              what="Claude Code couldn't start. It gave no reason. What it wrote is in Althar’s agents log."
            />
          ),
        },
      ]}
    />
  ),
}

/**
 * Something on this computer stops its agent (DEV-285), as `.codex` at a repository's root, a file, stopped every Codex
 * task of ai-teacher: no retry or other model gets past it, so it isn't tried again for the provider. The coordinator
 * puts it right, first, from the card; once it is gone, the step goes on by itself.
 */
export const WhatStopsItHere: Story = {
  // No other model gets past a file on this computer: none is offered.
  render: (args) => <Stuck {...args} />,
  args: {
    ...asked,
    step: 'Implement',
    what: (
      <>
        Codex can't start: <Code>~/projects/ai-teacher/.codex</Code> is a file, not a folder.
      </>
    ),
    fix: { label: 'Let the coordinator fix it', onFix: fn() },
    onAgain: fn(),
    primary: 'again',
  },
  play: async ({ canvasElement }) => {
    const [first] = within(canvasElement).getAllByRole('button')
    await expect(first).toHaveAccessibleName('Let the coordinator fix it')
  },
}

/** Asked: the card says the coordinator has it, and still lets the person try again or stop. */
export const WhatStopsItHereAsked: Story = {
  render: WhatStopsItHere.render,
  args: {
    ...WhatStopsItHere.args,
    fix: undefined,
    said: 'The coordinator is looking into it. This step goes on by itself once the cause is gone.',
  },
}

/** Not installed: Install opens the agent in Settings, where it is installed, then it is tried again. */
export const NotInstalled: Story = {
  args: {
    ...FailedToStart.args,
    what: "Codex isn't installed, or isn't on this Mac's PATH.",
    fix: { label: 'Install', onFix: fn() },
  },
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Install' }))
    await expect(args.fix?.onFix).toHaveBeenCalledOnce()
  },
}

/** It stopped without reporting, after a reminder: the lead is told what to do, first; reminding it again would do the same. */
export const NoReport: Story = {
  args: {
    ...asked,
    step: 'Implement',
    what: 'Codex stopped without saying whether the step is done.',
    tried: [{ id: 'reminded', what: 'Reminded it to report', result: 'it stopped again' }],
    onTell: fn(),
  },
  play: offers('Tell the lead', 'Continue with another model', 'Abandon this step'),
}

/** Gone quiet after Althar told it to carry on and started it again: told what to do, first. */
export const Stalled: Story = {
  args: {
    ...NoReport.args,
    what: 'Codex has gone quiet.',
    tried: [
      { id: 'carried_on', what: 'Told it to carry on', result: 'it stopped again' },
      { id: 'restarted', what: 'Started Codex again from the start', result: 'it stopped again' },
    ],
  },
  play: offers('Tell the lead', 'Continue with another model', 'Abandon this step'),
}

/** The same result again and again, after Althar told it to try another way: told what to do, first. */
export const Looping: Story = {
  args: {
    ...NoReport.args,
    what: 'Codex keeps getting the same result.',
    tried: [{ id: 'redirected', what: 'Told it to try another way', result: 'it did the same again' }],
  },
  play: offers('Tell the lead', 'Continue with another model', 'Abandon this step'),
}

/** It refused to go on: told what to do, first, or handed on. */
export const Refused: Story = {
  args: { ...NoReport.args, what: 'Codex refused to go on.', tried: [] },
  play: offers('Tell the lead', 'Continue with another model', 'Abandon this step'),
}

/** Long at it: let carry on, first, or told what to do instead, handed on, or stopped. */
export const OverBudget: Story = {
  args: {
    ...asked,
    step: 'Implement',
    what: 'Codex has worked on this step for 3 hours.',
    onTell: fn(),
    onAgain: fn(),
    primary: 'again',
    text: { again: 'Let Codex carry on', tryingAgain: 'Codex carries on' },
  },
  play: offers('Let Codex carry on', 'Tell the lead', 'Continue with another model', 'Abandon this step'),
}

const reviewText = {
  again: 'Review again',
  tryingAgain: 'Reviewing again',
  retry: 'Review with another model',
  retryLabel: 'Review with',
  abandon: 'Skip the review',
  abandoned: 'Skipped the review',
}

/** A reviewer that went quiet: another reviewer, first; a review is never told what to do. */
export const ReviewStalled: Story = {
  args: { ...asked, step: 'Review', what: 'Codex has gone quiet.', onAgain: fn(), primary: 'retry', text: reviewText },
  play: offers('Review with another model', 'Review again', 'Skip the review'),
}

/** A reviewer that ended without its report, reminded and handed on: what it last did, so nobody opens its thread to tell why. */
export const ReviewNoReport: Story = {
  args: {
    ...ReviewStalled.args,
    what: "Claude Code stopped without saying whether the step is done. Althar refused its call althar: report_review: Althar can't tell what this does, and this role only reads. It last said: “Althar refused my call to report_review, so the review wasn't filed. Here it is in full for you to pass on to the lead.”",
    tried: [
      { id: 'reminded', what: 'Reminded it to report', result: 'it stopped again' },
      { id: 'handed_on', what: 'Handed it to another model', result: 'that one stopped without a report too' },
    ],
  },
  play: offers('Review with another model', 'Review again', 'Skip the review'),
}

/** Out of rounds, with changes no review has seen: reviewed again, first, or accepted as it is. */
export const RoundLimit: Story = {
  args: {
    ...ReviewStalled.args,
    what: 'Reviewed 3 times; the last fixes weren’t reviewed. 2 findings open.',
    primary: 'again',
    text: { ...reviewText, abandon: 'Accept it as it is', abandoned: 'Accepted as it is' },
  },
  play: offers('Review again', 'Review with another model', 'Accept it as it is'),
}

/** The pull request, where Althar isn't connected to the host: connected first, then tried again. */
export const NotConnected: Story = {
  render: (args) => <Stuck {...args} />,
  args: {
    ...OneAltharDoes.args,
    ...asked,
    onAgain: fn(),
    what: "Althar isn't connected to this repository's host.",
    fix: { label: 'Connect', onFix: fn() },
  },
  play: offers('Connect', 'Try again', 'Go on without it'),
}

/** Every reason side by side, as the app asks about each. */
export const EveryReason: Story = {
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'restarted', node: <HandingOn {...args} {...Restarted.args} /> },
        { state: 'session ended', node: <HandingOn {...args} {...SessionEnded.args} /> },
        { state: 'failed to start', node: <HandingOn {...args} {...FailedToStart.args} /> },
        { state: 'service kept failing', node: <HandingOn {...args} {...ServiceKeptFailing.args} onReport={fn()} /> },
        { state: 'signed out', node: <HandingOn {...args} {...SignedOut.args} onReport={fn()} /> },
        { state: 'out of usage', node: <HandingOn {...args} {...OutOfUsage.args} onReport={fn()} /> },
        { state: 'no report', node: <HandingOn {...args} {...NoReport.args} /> },
        { state: 'stalled', node: <HandingOn {...args} {...Stalled.args} /> },
        { state: 'looping', node: <HandingOn {...args} {...Looping.args} /> },
        { state: 'refused', node: <HandingOn {...args} {...Refused.args} /> },
        { state: 'over budget', node: <HandingOn {...args} {...OverBudget.args} /> },
        { state: 'review stalled', node: <HandingOn {...args} {...ReviewStalled.args} /> },
        { state: 'round limit', node: <HandingOn {...args} {...RoundLimit.args} /> },
        { state: 'pull request, not connected', node: <Stuck {...args} {...NotConnected.args} /> },
        { state: 'pull request', node: <Stuck {...args} {...OneAltharDoes.args} onReport={fn()} /> },
      ]}
    />
  ),
}

export const AllStates: Story = {
  parameters: statesOn({ hover: 'button:first-of-type', focus: 'button:first-of-type', pressed: 'button:first-of-type' }),
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'waiting on you', node: <HandingOn {...args} /> },
        { state: 'no other agent', node: <Stuck {...args} /> },
        { state: 'bare', node: <Stuck {...args} read={undefined} output={undefined} /> },
        { state: 'nothing tried', node: <Stuck {...args} tried={[]} read={undefined} output={undefined} /> },
        { state: 'with report this', node: <Stuck {...args} read={undefined} output={undefined} onReport={() => {}} /> },
        { state: 'tell, hover', force: 'hover', node: <Stuck {...args} read={undefined} output={undefined} /> },
        { state: 'tell, focus', force: 'focus', node: <Stuck {...args} read={undefined} output={undefined} /> },
      ]}
    />
  ),
}

/** An agent that couldn't start for a git failure: the git subcommand and git's own line, the home folder shortened to ~ and any secret redacted. */
export const CouldntStartGit: Story = {
  args: {
    tried: [],
    read: undefined,
    output: undefined,
    what: "Codex couldn't start. git rev-parse: gitfile does not point to a valid repository: ~/.local/share/althar/worktrees/orchy/fix-login/orchy/.git.",
  },
}
export const CouldntStartGitDark: Story = { ...CouldntStartGit, globals: { theme: 'dark' } }
