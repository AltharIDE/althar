import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { TaskKind, TaskStatus } from '../../foundations/vocabulary'
import {
  CHANGE_BRANCH_PICTURES,
  CHANGE_CONFLICT,
  CHANGE_CHECKS_RUNNING,
  CHANGE_IN_MERGE_QUEUE,
  CHANGE_PERMISSION,
  CHANGE_PR_PICTURES,
  CHANGE_REPLIED_PICTURES,
  CHANGE_QUESTION,
  CHANGE_QUEUED,
  CHANGE_QUEUED_MIDWAY,
  CHANGE_NOTHING_BUILT,
  CHANGE_READY,
  CHANGE_RUNNING,
  CHANGE_RUNNING_PR,
  CHANGE_STOPPED,
  CHANGE_STUCK,
  KIND_CARDS,
  PLAIN_FILES,
  PLAIN_FINISHED,
  PLAIN_PICTURES,
  PLAIN_PICTURES_MAKING,
  PLAIN_WORKING,
  REVIEW_DRAFTED,
  REVIEW_RUNNING,
} from '../../fixtures/work/kinds'
import { QUESTION_LONG } from '../../fixtures/home/home'
import { States, statesOn, statesParameters } from '../../storybook/States'
import { cardStates, laneDecorator } from '../../storybook/lane'
import { SettleWays } from '../SettleWays/SettleWays'
import { BoardCard } from './BoardCard'
import { BranchChip, Fact, FactLine, PullChip } from './Chips'
import { GITHUB } from '../../fixtures/work/outputs'
import { NextStep } from '../../primitives/NextStep/NextStep'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Menu, MenuItem } from '../../primitives/Menu/Menu'

const resolveNow = fn()

/**
 * Where a card's next steps are: at most one violet, and, where there is layout to measure (a browser, not jsdom), the
 * strip they are in is the card's last row, its width, under every fact.
 */
const mainActionPlace = async (canvasElement: HTMLElement) => {
  const violet = canvasElement.querySelectorAll('button[class*="signal"], span[class*="signal"]')
  await expect(violet.length).toBeLessThanOrEqual(1)
  const card = canvasElement.querySelector('article')
  const strip = violet[0]?.closest('[class*="steps"]')
  if (card == null || strip == null || strip.getBoundingClientRect().width === 0) return
  const at = strip.getBoundingClientRect()
  const edge = card.getBoundingClientRect()
  await expect(Math.abs(edge.bottom - at.bottom)).toBeLessThanOrEqual(2)
  await expect(at.width).toBeGreaterThanOrEqual(edge.width - 4)
  for (const fact of canvasElement.querySelectorAll('[class*="fact"]'))
    await expect(at.top).toBeGreaterThanOrEqual(fact.getBoundingClientRect().bottom)
}

const meta = {
  title: 'Board/BoardCard',
  component: BoardCard,
  decorators: [laneDecorator],
  // What every card has; the rest is each story's own, so none carries another's track or chip.
  args: {
    status: TaskStatus.Running,
    word: CHANGE_RUNNING.word,
    kind: TaskKind.Change,
    at: '9m',
    title: CHANGE_RUNNING.title,
    onOpen: fn(),
  },
} satisfies Meta<typeof BoardCard>
export default meta
type Story = StoryObj<typeof meta>

/** A change at work: its step in cobalt, its kind, its steps, and its branch with how big it is so far. */
export const ChangeRunning: Story = {
  args: CHANGE_RUNNING,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    // Its step's word, on top and under its bar.
    await expect(card.getAllByText('Implement')).toHaveLength(2)
    // A change is the usual kind, so it isn't said.
    await expect(card.queryByText('Change')).toBeNull()
    await expect(card.getByRole('list', { name: 'Steps' })).toBeInTheDocument()
    await expect(card.getByText('kestrel/return-409-on-reused-idempotency-key')).toBeInTheDocument()
    // Nothing on it is pressed but the card itself.
    await expect(card.getAllByRole('button')).toHaveLength(1)
  },
}
/** Its menu, in the corner beside what a card has there: Copy link, and whatever else it can do without opening the card. */
export const WithItsMenu: Story = {
  args: {
    ...CHANGE_RUNNING,
    menu: (
      <Menu trigger={<IconButton icon="more" size="small" label="More for this task" />} label="This task" align="end" defaultOpen>
        <MenuItem icon="copy" onSelect={fn()}>
          Copy link
        </MenuItem>
      </Menu>
    ),
  },
}

export const WithItsMenuDark: Story = { ...WithItsMenu, globals: { theme: 'dark' } }

/** A follow-up on a change whose pull request is open: the pull request, and its checks so far. */
export const ChangeRunningWithItsPullRequest: Story = { args: CHANGE_RUNNING_PR }
/** In the person's own checkout, Local (ADR-091): said with its kind's word, nothing else about it changes. */
export const ChangeRunningLocal: Story = {
  args: { ...CHANGE_RUNNING, local: true },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Local')).toBeInTheDocument()
  },
}
export const ChangeRunningLocalDark: Story = { ...ChangeRunningLocal, globals: { theme: 'dark' } }
/**
 * On one of the workspace's workers (ADR-103): at rest it looks as one on the home does; hovered, a tag on its top edge names
 * the worker. Shown hovered here; a screen reader hears where it runs either way.
 */
export const RunsOnAWorker: Story = {
  args: { ...CHANGE_RUNNING, runsOn: { name: 'hermes-box' } },
  decorators: [(Story) => <div style={{ paddingTop: 14 }}>{Story()}</div>],
  parameters: { pseudo: { hover: ['article'] } },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Runs on hermes-box')).toBeInTheDocument()
    await expect(card.queryByText('Offline')).toBeNull()
    // The tag presses nothing: the card is still one button.
    await expect(card.getAllByRole('button')).toHaveLength(1)
  },
}
export const RunsOnAWorkerDark: Story = { ...RunsOnAWorker, globals: { theme: 'dark' } }
/** Its worker gone offline: a warm glyph and the word, not red, since nothing of its work is lost. */
export const RunsOnAWorkerOffline: Story = {
  args: { ...CHANGE_RUNNING, runsOn: { name: 'hermes-box', offline: true } },
  decorators: [(Story) => <div style={{ paddingTop: 14 }}>{Story()}</div>],
  parameters: { pseudo: { hover: ['article'] } },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Runs on hermes-box, offline')).toBeInTheDocument()
  },
}
/** A long worker name in a lane as narrow as beside the conversation: the tag stays inside the card's width, its name cut with "…". */
export const RunsOnAWorkerNarrow: Story = {
  args: { ...CHANGE_RUNNING, runsOn: { name: 'gpu-runner-frankfurt-02.internal.example', offline: true } },
  decorators: [(Story) => <div style={{ width: 186, paddingTop: 14 }}>{Story()}</div>],
  parameters: { pseudo: { hover: ['article'] } },
  play: async ({ canvasElement }) => {
    const tag = canvasElement.querySelector<HTMLElement>('article > p')!
    const card = canvasElement.querySelector('article')!
    // Cut on screen, said whole on hover.
    await expect(tag.title).toBe('Runs on gpu-runner-frankfurt-02.internal.example, offline')
    // Where there is layout to measure (a browser, not jsdom): inside the card's width.
    if (card.getBoundingClientRect().width === 0) return
    await expect(tag.getBoundingClientRect().right).toBeLessThanOrEqual(card.getBoundingClientRect().right)
  },
}
/** Working toward a release branch rather than the default (ADR-093): the branch, quietly, at its foot. */
export const ChangeTowardARelease: Story = {
  args: { ...CHANGE_RUNNING, toward: 'release/0.8.0' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Toward release/0.8.0')).toBeInTheDocument()
  },
}

/** Several changes in one task (a task is a conversation plus parts): how many, quietly at its foot, apart from where it stands. */
export const SeveralChanges: Story = { args: { ...CHANGE_RUNNING_PR, changes: 3 } }

/** Several changes, each with its mark: one sentence for them all, naming only the exception, and a mark for each at the foot. */
export const SeveralChangesMarked: Story = {
  args: {
    ...CHANGE_READY,
    foot: (
      <FactLine>
        <Fact tone="danger">Lane heights: checks failing</Fact>
      </FactLine>
    ),
    changes: 3,
    marks: [
      { name: 'Add a retry', says: 'Add a retry: ready to merge', tone: 'signal' },
      { name: 'Lane heights', says: 'Lane heights: checks failing', tone: 'danger' },
      { name: 'Card sizes', says: 'Card sizes: ready to merge', tone: 'signal' },
    ],
  },
}
export const ChangeTowardAReleaseDark: Story = { ...ChangeTowardARelease, globals: { theme: 'dark' } }
export const ReadyToAccept: Story = {
  args: CHANGE_READY,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Ready to accept')).toBeInTheDocument()
    await expect(card.getByText('#1187')).toBeInTheDocument()
    await expect(card.getByText('All 8 checks passed')).toBeInTheDocument()
    await expect(card.queryByText(/Review/)).not.toBeInTheDocument()
  },
}
/*
 * A ready change's foot, as the board says it: what blocks first, then what to do, then what is fine. Where the facts
 * don't fit on one line they are a list, a glyph column and no middots; the next step is the strip under them.
 */
const readyFoot = (
  width: number,
  stacked: boolean,
  facts: ReadonlyArray<{ words: string; icon?: 'up' | 'branch' | 'close' | 'check'; tone: 'warm' | 'danger' | 'live' | 'ok' }>,
  step?: string,
) => ({
  render: () => (
    <div style={{ width }}>
      <BoardCard
        status={TaskStatus.Yours}
        word="Ready to accept"
        kind={TaskKind.Change}
        at="31m"
        title="Drop any file or folder onto the composer"
        object={<PullChip host={GITHUB} repo="althar" number={344} add={412} del={37} />}
        foot={
          <FactLine stacked={stacked}>
            {facts.map((one) => (
              <Fact key={one.words} {...(one.icon === undefined ? {} : { icon: one.icon })} tone={one.tone}>
                {one.words}
              </Fact>
            ))}
          </FactLine>
        }
        next={
          step !== undefined && (
            <NextStep signal onPress={fn()} label={`${step} to #344`}>
              {step}
            </NextStep>
          )
        }
      />
    </div>
  ),
})
/**
 * The follow-up pull request a fix opened after the first merged, its checks running: under way, as a first pull request's is,
 * never in Needs you nor "Ready to accept" while they run. One row for the pull request, and none for the branch that holds
 * the same lines.
 */
const followUp = (running: boolean) => ({
  render: () => (
    <div style={{ width: 360 }}>
      <BoardCard
        status={running ? TaskStatus.Running : TaskStatus.Yours}
        word={running ? 'Checks running' : 'Ready to accept'}
        kind={TaskKind.Change}
        at="2m"
        title="Usage card drops the time breakdown"
        object={<PullChip host={GITHUB} repo="althar" number={767} add={1} del={42} />}
        foot={
          <FactLine>
            {running ? (
              <Fact tone="live">Checks running, 7 of 12 passed</Fact>
            ) : (
              <Fact icon="check" tone="ok">
                All 12 checks passed
              </Fact>
            )}
          </FactLine>
        }
        next={
          !running && (
            <NextStep signal onPress={fn()} label="Accept and merge #767">
              Accept and merge
            </NextStep>
          )
        }
      />
    </div>
  ),
})
export const FollowUpChecksRunning: Story = {
  ...followUp(true),
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Checks running')).toBeInTheDocument()
    await expect(card.getByText('Checks running, 7 of 12 passed')).toBeInTheDocument()
    await expect(card.queryByText('Ready to accept')).not.toBeInTheDocument()
    await expect(card.queryByText('Accept and merge')).not.toBeInTheDocument()
    await expect(card.getAllByText('+1')).toHaveLength(1)
  },
}
export const FollowUpChecksRunningDark: Story = { ...FollowUpChecksRunning, globals: { theme: 'dark' } }
/**
 * Its merge asked for, Althar merges it once its checks pass: under way however long they run, its word and
 * its checks saying so, never in Needs you (#1381).
 */
export const MergesOnceChecksPass: Story = {
  render: () => (
    <div style={{ width: 360 }}>
      <BoardCard
        status={TaskStatus.Running}
        word="Checks running"
        kind={TaskKind.Change}
        at="52m"
        title="A worker run's preview opens beside, with its link"
        object={<PullChip host={GITHUB} repo="althar" number={1381} add={927} del={81} />}
        foot={
          <FactLine>
            <Fact tone="live">Checks running, 41 of 43 passed</Fact>
          </FactLine>
        }
      />
    </div>
  ),
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Checks running')).toBeInTheDocument()
    await expect(card.queryByText('Merges once checks pass')).not.toBeInTheDocument()
    await expect(card.queryByText('Ready to accept')).not.toBeInTheDocument()
  },
}
/** Its checks ran too long for Althar to see them through, and no merge was asked for: the person's, asked to look at them. */
export const ChecksRanTooLong: Story = {
  render: () => (
    <div style={{ width: 360 }}>
      <BoardCard
        status={TaskStatus.Yours}
        word="Look at its checks"
        kind={TaskKind.Change}
        at="52m"
        title="A worker run's preview opens beside, with its link"
        object={<PullChip host={GITHUB} repo="althar" number={1381} add={927} del={81} />}
        foot={
          <FactLine>
            <Fact tone="live">Checks running, 41 of 43 passed</Fact>
          </FactLine>
        }
      />
    </div>
  ),
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Look at its checks')).toBeInTheDocument()
  },
}
export const FollowUpChecksPassed: Story = {
  ...followUp(false),
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Ready to accept')).toBeInTheDocument()
    await expect(card.getByText('All 12 checks passed')).toBeInTheDocument()
  },
}
export const FollowUpChecksPassedDark: Story = { ...FollowUpChecksPassed, globals: { theme: 'dark' } }
/** No line of facts starts with a middot, wherever it wraps. */
const noStrayDots = async (canvasElement: HTMLElement) => {
  for (const part of canvasElement.querySelectorAll('[class*="factLinePart"]'))
    await expect((part.textContent ?? '').trimStart().startsWith('·')).toBe(false)
}
const THE_FACTS = [
  { words: 'The push should resolve the conflict with main', icon: 'up', tone: 'warm' },
  { words: 'Checks running, 11 of 12 passed', tone: 'live' },
] as const
/** The card that was ugly: commits to push that resolve a conflict, checks running, on a narrow card. A list, not a wrapped line. */
export const ReadyPushResolvesConflictNarrow: Story = {
  ...readyFoot(260, true, THE_FACTS, 'Push 5 commits'),
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getAllByRole('listitem')).toHaveLength(2)
    await expect(card.queryByText('·')).not.toBeInTheDocument()
    await noStrayDots(canvasElement)
    await expect(card.queryByText(/^Conflicts with main/)).not.toBeInTheDocument()
    const button = card.getByRole('button', { name: 'Push 5 commits to #344' })
    await userEvent.click(button)
    // Pressed with the mouse, it shows no focus ring.
    await expect(button.matches(':focus-visible')).toBe(false)
    await expect(getComputedStyle(button).outlineStyle).not.toBe('solid')
  },
}
/** Left to itself, on a narrow card the facts become a list; its width is measured, so the story is laid out in a browser. */
export const ReadyFactsMeasuredNarrow: Story = {
  render: () => (
    <div style={{ width: 260 }}>
      <BoardCard
        status={TaskStatus.Yours}
        word="Ready once pushed"
        kind={TaskKind.Change}
        at="31m"
        title="Drop any file or folder onto the composer"
        foot={
          <FactLine>
            {THE_FACTS.map((one) => (
              <Fact key={one.words} {...('icon' in one ? { icon: one.icon } : {})} tone={one.tone}>
                {one.words}
              </Fact>
            ))}
          </FactLine>
        }
      />
    </div>
  ),
  play: async ({ canvasElement }) => {
    const line = canvasElement.querySelector('[class*="factLine"]')
    // jsdom has no layout to measure; a browser does.
    if (line !== null && line.scrollWidth > 0) await expect(line).toHaveAttribute('data-stacked')
  },
}
/** What needs the lead is words with an arrow in the strip, not a button: the card opens its task, where the lead is told. */
export const ReadyAskTheLead: Story = {
  render: () => (
    <div style={{ width: 300 }}>
      <BoardCard
        status={TaskStatus.Yours}
        word="Not ready to accept"
        kind={TaskKind.Change}
        at="1h"
        title="Queue refunds that hit the rate limit"
        object={<PullChip host={GITHUB} repo="kestrel-api" number={1191} add={236} del={41} />}
        foot={
          <FactLine>
            <Fact icon="close" tone="danger">
              harness / verify failed
            </Fact>
          </FactLine>
        }
        next={<NextStep>Ask the lead to fix it</NextStep>}
        onOpen={fn()}
      />
    </div>
  ),
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Ask the lead to fix it')).toBeInTheDocument()
    // Only the card's own button: the words are its link.
    await expect(card.getAllByRole('button')).toHaveLength(1)
  },
}
/** Failed checks block, so they come before what is still running. */
export const ReadyChecksFailedNarrow: Story = {
  ...readyFoot(
    260,
    true,
    [
      { words: 'harness / verify failed', icon: 'close', tone: 'danger' },
      { words: 'Checks running, 3 of 4 passed', tone: 'live' },
    ],
    'Push 2 commits',
  ),
  play: async ({ canvasElement }) => {
    const items = within(canvasElement).getAllByRole('listitem')
    await expect(items.map((item) => item.textContent)).toEqual(['harness / verify failed', 'Checks running, 3 of 4 passed'])
    await noStrayDots(canvasElement)
  },
}
/**
 * Where the project pushes its leads' commits on their own (ADR-072), Push shows only for those Althar held, with why: here,
 * someone pushed to the pull request outside Althar, so the lead's commit waits rather than going on top unseen.
 */
export const ReadyPushHeldNarrow: Story = {
  ...readyFoot(
    260,
    true,
    [
      { words: '7 checks failed', icon: 'close', tone: 'danger' },
      { words: 'Someone else pushed to PR #344', icon: 'up', tone: 'warm' },
    ],
    'Push 1 commit',
  ),
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      '7 checks failed',
      'Someone else pushed to PR #344',
    ])
    await expect(card.getByRole('button', { name: 'Push 1 commit to #344' })).toBeVisible()
    await noStrayDots(canvasElement)
  },
}
/**
 * Failing checks its lead brought to the person rather than fixing (ADR-070): only the check that fails, its lead's line being in
 * its task; nothing to ask of the lead, which said what would fix it.
 */
export const ReadyChecksBroughtBackNarrow: Story = {
  render: () => (
    <div style={{ width: 260 }}>
      <BoardCard
        status={TaskStatus.Yours}
        word="Not ready to accept"
        kind={TaskKind.Change}
        at="31m"
        title="Drop any file or folder onto the composer"
        object={<PullChip host={GITHUB} repo="althar" number={344} add={412} del={37} />}
        foot={
          <FactLine>
            <Fact icon="close" tone="danger">
              runtime (windows) failed
            </Fact>
          </FactLine>
        }
      />
    </div>
  ),
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector('[class*="factLine"]')?.textContent).toBe('runtime (windows) failed')
    await expect(within(canvasElement).queryByRole('button', { name: /fix/i })).not.toBeInTheDocument()
    await noStrayDots(canvasElement)
  },
}
/** Everything fine: one fact, green, nothing to push. */
export const ReadyAllGreen: Story = {
  ...readyFoot(260, true, [{ words: 'All 12 checks passed', icon: 'check', tone: 'ok' }], 'Accept and merge'),
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('All 12 checks passed')).toBeInTheDocument()
    await noStrayDots(canvasElement)
  },
}
/** Two short facts on a wide card stay on one line, a middot between them and none before the first. */
export const ReadyFactsOnOneLine: Story = {
  ...readyFoot(
    420,
    false,
    [
      { words: 'test failed', icon: 'close', tone: 'danger' },
      { words: 'Checks running, 3 of 4 passed', tone: 'live' },
    ],
    'Push 2 commits',
  ),
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.queryAllByRole('listitem')).toHaveLength(0)
    await expect(card.getAllByText('·')).toHaveLength(1)
    // On one line a middot sits between facts, never before the first.
    await expect((canvasElement.querySelector('[class*="factLinePart"]')?.textContent ?? '').startsWith('·')).toBe(false)
  },
}
/** A conflict its lead couldn't resolve: warm, with a glyph, and why under the title. */
/** In its branch's merge queue: its steps are all done, none on, and the words at the top say where it stands. */
export const InMergeQueue: Story = {
  args: CHANGE_IN_MERGE_QUEUE,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('In the merge queue')).toBeInTheDocument()
    const track = card.getByRole('list', { name: 'Steps' }).textContent ?? ''
    // Both steps are done: the word for one on it is never in the track.
    await expect(track).not.toMatch(/now/)
    await expect(track.match(/done/g)).toHaveLength(2)
  },
}
export const InMergeQueueDark: Story = { ...InMergeQueue, globals: { theme: 'dark' } }
/** Its checks run on the code host: no step is on, and the track has no loading fill; the words at the top say it runs. */
export const ChecksRunning: Story = {
  args: CHANGE_CHECKS_RUNNING,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Checks running')).toBeInTheDocument()
    const track = card.getByRole('list', { name: 'Steps' }).textContent ?? ''
    await expect(track).not.toMatch(/now/)
    await expect(track.match(/done/g)).toHaveLength(2)
  },
}
export const ChecksRunningDark: Story = { ...ChecksRunning, globals: { theme: 'dark' } }
export const MergeConflict: Story = { args: CHANGE_CONFLICT }
/** Files by name, three at most; a long unbroken word still wraps inside the card at its narrowest. */
export const MergeConflictLongNote: Story = {
  args: {
    ...CHANGE_CONFLICT,
    why: 'The lead couldn’t resolve the conflict with main in accounts.test.ts, heldKept.test.ts, packages/runtime/tests/aVeryLongFileNameThatHasNoPlaceToBreakAtAll.test.ts and 3 more. origin/main isn’t merged into the branch.',
  },
  decorators: [(Story) => <div style={{ width: 232 }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const why = canvasElement.querySelector('[class*="why"]') as HTMLElement
    await expect(why.scrollWidth).toBeLessThanOrEqual(why.clientWidth)
  },
}
/**
 * A conflict Althar didn't ask its lead to resolve, though its rules say to:
 * why, in one line, and Resolve now, which asks the lead anyway (ADR-030).
 */
export const MergeConflictNotAsked: Story = {
  args: {
    ...CHANGE_CONFLICT,
    why: undefined,
    foot: (
      <FactLine>
        <Fact icon="branch" tone="warm">
          It has no lead yet to ask.
        </Fact>
      </FactLine>
    ),
    next: (
      <NextStep signal onPress={resolveNow}>
        Resolve now
      </NextStep>
    ),
  },
  play: async ({ canvasElement, args }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Merge conflict')).toBeInTheDocument()
    await userEvent.click(card.getByRole('button', { name: 'Resolve now' }))
    await expect(resolveNow).toHaveBeenCalledOnce()
    // Its own button: the card doesn't open.
    await expect(args.onOpen).not.toHaveBeenCalled()
  },
}
export const Permission: Story = {
  args: CHANGE_PERMISSION,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    // What it asks, in one line: the command it would run.
    await expect(card.getByText(/backfill-idempotency/).closest('p')).toHaveTextContent('Wants to run bun run')
    // Answered in its task: no Allow here.
    await expect(card.queryByText('Allow')).not.toBeInTheDocument()
  },
}
export const Question: Story = { args: CHANGE_QUESTION }
/** A lead's free-form question as the board gives it: the headline as the card's line, and Answer. The paragraph it came with is in the task. */
export const QuestionNoOptions: Story = {
  args: { ...CHANGE_QUESTION, why: QUESTION_LONG.title, next: <NextStep signal>Answer</NextStep> },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText(QUESTION_LONG.title)).toBeInTheDocument()
    await expect(card.queryByText(/^ADR-070 says/)).not.toBeInTheDocument()
  },
}
export const Stuck: Story = { args: CHANGE_STUCK }

/** Its step stuck on something that failed: said as a problem, and its strip offers what fixes it, from the card. */
const SIGNED_OUT = {
  ...CHANGE_STUCK,
  problem: 'Claude Code is signed out.',
  next: (
    <NextStep signal onPress={() => undefined}>
      Sign in again
    </NextStep>
  ),
}
export const StuckSignedOut: Story = {
  args: SIGNED_OUT,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByRole('alert')).toHaveTextContent('Claude Code is signed out.')
    await expect(card.getByRole('button', { name: 'Sign in again' })).toBeVisible()
    await mainActionPlace(canvasElement)
  },
}

/** In a lane as narrow as beside the conversation: its top stays one line, the kind giving way first, then the word. */
export const NarrowTop: Story = {
  args: { ...CHANGE_READY, local: true },
  decorators: [(Story) => <div style={{ width: 186 }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const top = canvasElement.querySelector('article > div')!
    const at = within(canvasElement).getByText(CHANGE_READY.at!)
    await expect(within(canvasElement).getByText('Ready to accept')).toBeInTheDocument()
    // Where there is layout to measure (a browser, not jsdom): one line, as tall as how long is, and how long whole.
    if (top.getBoundingClientRect().width === 0) return
    await expect(top.getBoundingClientRect().height).toBeLessThan(at.getBoundingClientRect().height * 2)
    await expect(at.scrollWidth).toBeLessThanOrEqual(at.clientWidth)
  },
}
export const ReviewRunning: Story = {
  args: REVIEW_RUNNING,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    // Someone else's pull request: its number whole, and whose it is.
    await expect(card.getByText('#1202')).toBeInTheDocument()
    await expect(card.getByText('okafor-dev')).toBeInTheDocument()
    await expect(card.getByText('Review')).toBeInTheDocument()
  },
}
export const ReviewDrafted: Story = {
  args: REVIEW_DRAFTED,
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('3 findings')).toBeInTheDocument()
  },
}
/** A plain task says where it stands and nothing of its kind. */
export const PlainWorking: Story = {
  args: PLAIN_WORKING,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Working')).toBeInTheDocument()
    await expect(card.queryByText('Change')).not.toBeInTheDocument()
    await expect(card.queryByRole('list', { name: 'Steps' })).not.toBeInTheDocument()
  },
}
/** A change that built nothing: what its lead leaves to the person under the title, Done and Keep for later in its corner, no Accept. */
export const ChangeNothingBuilt: Story = {
  args: { ...CHANGE_NOTHING_BUILT, corner: <SettleWays onDone={fn()} onKeep={fn()} doneHint="Settle it where it is." /> },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Nothing built')).toBeInTheDocument()
    await userEvent.hover(card.getByText('Nothing built'))
    await expect(card.getByRole('button', { name: 'Done' })).toBeInTheDocument()
    await expect(card.getByRole('button', { name: 'Keep for later' })).toBeInTheDocument()
    await expect(card.queryByText('Ready to accept')).not.toBeInTheDocument()
  },
}
/**
 * A prototype that finished on its branch, with no pull request: Keep for later in its corner, as any kind of task has, and
 * no Done, as it settles by being accepted or discarded.
 */
export const PrototypeOnItsBranch: Story = {
  args: {
    status: TaskStatus.Yours,
    word: 'Ready to accept',
    kind: TaskKind.Change,
    at: 'Nov 18',
    title: 'Prototype: a terminal and runs you can see',
    object: <BranchChip name="althar/prototype-a-terminal-and-runs" add={642} del={38} />,
    corner: <SettleWays onKeep={fn()} keepHint="Take it out of Needs you as it is. Writing to it brings it back." />,
  },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await userEvent.hover(card.getByText('Ready to accept'))
    await expect(card.getByRole('button', { name: 'Keep for later' })).toBeInTheDocument()
    await expect(card.queryByRole('button', { name: 'Done' })).not.toBeInTheDocument()
  },
}
/** Finished: its Done and Keep for later in its corner, shown as it is hovered or has the focus. */
export const PlainFinished: Story = {
  args: { ...PLAIN_FINISHED, corner: <SettleWays onDone={fn()} onKeep={fn()} doneHint="Settle it, and stop its page." /> },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await userEvent.hover(card.getByText('Finished'))
    await expect(card.getByRole('button', { name: 'Done' })).toBeInTheDocument()
    await expect(card.getByRole('button', { name: 'Keep for later' })).toBeInTheDocument()
  },
}
export const PlainWithPictures: Story = {
  args: PLAIN_PICTURES,
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getAllByRole('img')).toHaveLength(3)
  },
}
/** One of its pictures still being made, in its place. */
export const PlainWithAPictureBeingMade: Story = {
  args: PLAIN_PICTURES_MAKING,
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Being made')).toBeInTheDocument()
  },
}
export const PlainWithFiles: Story = {
  args: PLAIN_FILES,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    // The name whole, and its folders before it, which give way first, whole.
    await expect(card.getByTitle('docs/releases/partners/release-notes-0.4.md')).toHaveTextContent(/release-notes-0\.4\.md$/)
  },
}
/** Waiting for a free agent before any work: only its title, its status and why. */
export const WaitingForAnAgent: Story = { args: CHANGE_QUEUED }
/** Waiting for a free agent after real work: its done steps and branch stay, and the step it waits for is empty and still. */
export const WaitingForAnAgentMidway: Story = { args: CHANGE_QUEUED_MIDWAY }
/** Waiting while more agents are busy than the computer runs at once, by what the person started: how many more. */
export const WaitingOverTheNumber: Story = {
  args: { ...CHANGE_QUEUED_MIDWAY, why: '6 of 6 agents busy on this Mac, and 1 more' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('6 of 6 agents busy on this Mac, and 1 more')).toBeInTheDocument()
  },
}
/** Its folder being set up before its lead starts: under way, saying what holds it, with no step begun and no clock. */
export const SettingUp: Story = {
  args: { ...CHANGE_QUEUED, status: TaskStatus.Running, word: 'Installing dependencies', why: undefined },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Installing dependencies')).toBeInTheDocument()
    await expect(card.queryByText('Stopped')).toBeNull()
    await expect(card.queryByRole('button', { name: 'Carry on' })).toBeNull()
  },
}
/** Stopped, as the board shows it: Carry on, which tells its lead to go on, the strip at its foot. */
export const Stopped: Story = {
  args: {
    ...CHANGE_STOPPED,
    next: (
      <NextStep signal onPress={fn()}>
        Carry on
      </NextStep>
    ),
  },
  play: async ({ canvasElement }) => {
    await mainActionPlace(canvasElement)
  },
}
const carryOn = fn()
/**
 * Stopped, with a conflict its lead wasn't asked about: what stopped it and when lead, the conflict is one quiet line under them,
 * and Carry on, which tells the lead to merge the default branch in on its way, is the one thing to press, on the strip at its foot.
 */
export const StoppedInConflict: Story = {
  args: {
    status: TaskStatus.Stopped,
    word: 'Stopped',
    kind: TaskKind.Change,
    at: 'Oct 27',
    title: 'Nightly dependency check, 27 Oct',
    why: 'Stopped by Althar',
    from: 'Nightly dependency check',
    object: <BranchChip name="althar/nightly-dependency-check-27-oct" add={287} del={375} />,
    foot: (
      <FactLine>
        <Fact icon="branch" tone="warm">
          Conflicts with the default branch
        </Fact>
      </FactLine>
    ),
    next: (
      <NextStep signal onPress={carryOn}>
        Carry on
      </NextStep>
    ),
  },
  play: async ({ canvasElement, args }) => {
    const card = within(canvasElement)
    await expect(card.getByText('Stopped by Althar')).toBeInTheDocument()
    await expect(card.getByText('Conflicts with the default branch')).toBeInTheDocument()
    await expect(card.queryByRole('button', { name: 'Resolve now' })).toBeNull()
    await userEvent.click(card.getByRole('button', { name: 'Carry on' }))
    await expect(carryOn).toHaveBeenCalledOnce()
    await expect(args.onOpen).not.toHaveBeenCalled()
    await mainActionPlace(canvasElement)
  },
}
/** A failed check and Push: the check at its foot, Push the strip under it, the card's width. */
export const ReadyChecksFailedWithPush: Story = {
  ...readyFoot(340, false, [{ words: '7 checks failed', icon: 'close', tone: 'danger' }], 'Push 1 commit'),
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('button', { name: 'Push 1 commit to #344' }).className).toMatch(/signal/)
    await mainActionPlace(canvasElement)
  },
}
export const Current: Story = { args: { current: true } }
export const LongTitle: Story = {
  args: {
    title: 'Return 409 when a refund idempotency key is reused across partners, and say which partner reused it first in the response body',
  },
}
/** The kinds' words, in another language. */
export const Translated: Story = {
  args: {
    ...REVIEW_RUNNING,
    kind: TaskKind.Review,
    text: { kind: { [TaskKind.Change]: 'Änderung', [TaskKind.Review]: 'Prüfung', [TaskKind.Plain]: '' } },
  },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Prüfung')).toBeInTheDocument()
  },
}

export const Opening: Story = {
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: CHANGE_RUNNING.title }))
    await expect(args.onOpen).toHaveBeenCalledOnce()
  },
}

/** Without a way to open it, its title is words, and nothing on it is a button. */
export const NothingOpensIt: Story = {
  args: { onOpen: undefined },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).queryByRole('button')).not.toBeInTheDocument()
  },
}

/** A task an automation's run started: which one, quietly, at its foot. Still nothing to press but the card. */
export const FromAnAutomation: Story = {
  args: { ...REVIEW_RUNNING, from: 'Morning review' },
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByText('From Morning review')).toBeInTheDocument()
    await expect(card.getAllByRole('button')).toHaveLength(1)
  },
}

export const AllStates: Story = {
  parameters: statesOn(cardStates),
  render: (args) => (
    <States
      size="wide"
      cells={[
        ...KIND_CARDS.map(({ id, card }) => ({ state: id, node: <BoardCard {...card} onOpen={args.onOpen} /> })),
        { state: 'stuck, signed out', node: <BoardCard {...SIGNED_OUT} onOpen={args.onOpen} /> },
        {
          state: 'narrow',
          node: (
            <div style={{ width: 186 }}>
              <BoardCard {...CHANGE_READY} local onOpen={args.onOpen} />
            </div>
          ),
        },
        { state: 'done', node: <BoardCard {...args} status={TaskStatus.Done} word="Done" /> },
        { state: 'current', node: <BoardCard {...args} current /> },
        { state: 'from an automation', node: <BoardCard {...args} from="Nightly bump" /> },
        { state: 'started by a lead', node: <BoardCard {...args} startedBy="Prototype the browser" /> },
        {
          state: 'started by a lead, opens it',
          node: <BoardCard {...args} startedBy="Prototype the browser" onOpenStartedBy={() => undefined} />,
        },
        { state: 'nothing opens it', node: <BoardCard {...args} onOpen={undefined} /> },
        { state: 'hover', node: <BoardCard {...args} /> },
        { state: 'focus', node: <BoardCard {...args} /> },
        { state: 'pressed', node: <BoardCard {...args} /> },
      ]}
    />
  ),
}

/** A task another task's lead started (ADR-097): its foot names that task, as an automation's run names its automation. */
export const StartedByALead: Story = {
  args: {
    status: TaskStatus.Running,
    word: 'Implement',
    kind: TaskKind.Change,
    at: '2m',
    title: 'Built-in browser beside the conversation',
    startedBy: 'Prototype the browser',
  },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Started by').closest('p')).toHaveTextContent('Started by Prototype the browser')
  },
}

/** The line is one line high and stays inside its card. */
async function expectOneLine(line: HTMLElement) {
  const card = line.closest('article')!.getBoundingClientRect()
  await expect(line.getBoundingClientRect().height).toBeLessThan(18)
  for (const el of [line, ...line.querySelectorAll(':scope > *, :scope > * > *:not([role=listitem])')]) {
    const box = el.getBoundingClientRect()
    // what overflows is clipped by its own box, so the box itself must sit in the card
    await expect(box.right).toBeLessThanOrEqual(card.right)
  }
  for (const el of line.querySelectorAll('span, button')) {
    if (el.scrollWidth > el.clientWidth)
      await expect(getComputedStyle(el).textOverflow === 'ellipsis' || getComputedStyle(el).overflow === 'hidden').toBe(true)
  }
}

/** A long parent title never makes the foot run to two lines: "Started by" stays whole and the title is cut with "…". */
export const StartedByALongTitle: Story = {
  args: {
    ...StartedByALead.args,
    title: "Prototype: redesign the issue switch under a task's issue",
    startedBy: 'Only-part-of switch sits under the issue, not beside it, and then keeps going on and on',
    onOpenStartedBy: fn(),
  },
  decorators: [(Story) => <div style={{ width: 220 }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const link = within(canvasElement).getByRole('button', { name: /Only-part-of/ })
    await expectOneLine(link.closest('p')!)
    await expect(link.scrollWidth).toBeGreaterThan(link.clientWidth)
    await expect(link.closest('p')).toHaveAttribute(
      'title',
      'Started by Only-part-of switch sits under the issue, not beside it, and then keeps going on and on',
    )
  },
}

/** The same without a link, at the narrowest a lane goes: the label stays whole, the title gives way. */
export const StartedByALongTitleNoLink: Story = {
  args: { ...StartedByALongTitle.args, onOpenStartedBy: undefined },
  decorators: [(Story) => <div style={{ width: 200 }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const label = within(canvasElement).getByText('Started by')
    await expectOneLine(label.closest('p')!)
    await expect(label.scrollWidth).toBe(label.clientWidth)
  },
}

/** An automation's long name and a changes count with marks: each footer keeps to one line inside the card. */
export const LongFooters: Story = {
  args: {
    ...StartedByALead.args,
    startedBy: undefined,
    from: 'A nightly automation with a name much too long for a narrow lane to hold',
    changes: 3,
    marks: [
      { name: 'a', says: 'a: checks passing', tone: 'ok' },
      { name: 'b', says: 'b: checks failing', tone: 'ok' },
    ],
  },
  decorators: [(Story) => <div style={{ width: 200 }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const from = within(canvasElement).getByText(/A nightly automation/)
    await expectOneLine(from.closest('p')!)
    await expect(from.closest('p')).toHaveAttribute('title', expect.stringContaining('A nightly automation'))
    await expectOneLine(within(canvasElement).getByText('3 changes').closest('p')!)
  },
}

/** More marks than the card is wide: the row stays one line and inside the card; each mark keeps its meaning on hover. */
export const CrowdedMarks: Story = {
  args: {
    ...StartedByALead.args,
    startedBy: undefined,
    changes: 40,
    marks: Array.from({ length: 40 }, (_, at) => ({ name: `c${at}`, says: `c${at}: checks passing`, tone: 'ok' as const })),
  },
  decorators: [(Story) => <div style={{ width: 200 }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const row = within(canvasElement).getByText('40 changes').closest('p')!
    await expectOneLine(row)
    await expect(within(row).getAllByRole('listitem')[0]).toHaveAttribute('title', 'c0: checks passing')
  },
}

/** Where the parent's title opens the parent, apart from the card's own press: it is a link, not part of the card's button. */
export const StartedByALeadOpensIt: Story = {
  args: { ...StartedByALead.args, onOpen: fn(), onOpenStartedBy: fn() },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Prototype the browser' }))
    await expect(args.onOpenStartedBy).toHaveBeenCalledOnce()
    await expect(args.onOpen).not.toHaveBeenCalled()
  },
}

/**
 * Merging, as Althar carries the merge the person asked for: its word says it, and nothing else does. No line under its title,
 * and no checks that passed already.
 */
export const Merging: Story = {
  args: { ...CHANGE_RUNNING_PR, word: 'Merging', foot: undefined },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Merging')).toBeVisible()
    await expect(canvasElement.textContent).not.toMatch(/checks pass|Code host api|merge queue/)
  },
}

/** One merge of a task's two pull requests, as its card says it: both green, one in and the other queued, one refused. */
export const OneMergeOfTwo: Story = {
  parameters: statesParameters,
  render: (args) => {
    const title = 'Phone app ready for App Review: demo, privacy policy'
    const object = <PullChip host={GITHUB} repo="althar" number={1565} add={412} del={37} />
    const card = { ...CHANGE_IN_MERGE_QUEUE, title, object, foot: undefined, onOpen: args.onOpen }
    return (
      <States
        size="wide"
        cells={[
          { state: 'both green', node: <BoardCard {...card} word="Merging" at="12m" /> },
          { state: 'one merged, the other queued', node: <BoardCard {...card} at="16m" /> },
          { state: 'one refused', node: <BoardCard {...CHANGE_READY} title={title} object={object} onOpen={args.onOpen} /> },
        ]}
      />
    )
  },
}

/** A branch and no pull request: its lead's pictures above the branch chip, not instead of it. */
export const BranchWithPictures: Story = {
  args: CHANGE_BRANCH_PICTURES,
  play: async ({ canvasElement }) => {
    const card = within(canvasElement)
    await expect(card.getByLabelText('Pictures')).toBeVisible()
    await expect(card.getByText(/\+1126/)).toBeVisible()
  },
}
export const PullRequestWithPictures: Story = { args: CHANGE_PR_PICTURES }
export const RepliedWithPictures: Story = { args: CHANGE_REPLIED_PICTURES }

/** A card's foot where Althar couldn't look at a conflict for a git failure, with what git said. */
const unsentFoot = (why: string): Story => ({
  args: {
    ...CHANGE_CONFLICT,
    why: undefined,
    foot: (
      <FactLine>
        <Fact icon="branch" tone="warm">
          {why}
        </Fact>
      </FactLine>
    ),
    next: (
      <NextStep signal onPress={resolveNow}>
        Resolve now
      </NextStep>
    ),
  },
})
export const CouldntFetch: Story = unsentFoot(
  "Althar couldn’t fetch main to merge it with the branch here: could not read Username for 'https://github.com': terminal prompts disabled.",
)
export const CouldntFetchDark: Story = { ...CouldntFetch, globals: { theme: 'dark' } }
/** Git's line, as when the folder's link to its repository broke. */
export const CouldntRead: Story = unsentFoot(
  'Althar couldn’t read the branch here: gitfile does not point to a valid repository: ~/.local/share/althar/worktrees/orchy/fix-login/orchy/.git.',
)
export const CouldntReadDark: Story = { ...CouldntRead, globals: { theme: 'dark' } }
