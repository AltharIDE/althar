/* What a setting makes, drawn as it will be seen: the review's seal, the plan, the pull request, and who differs. */

import { formats } from '../../../../formats'

const { list, number, plural } = formats('en-GB')

/** ReviewSeal: the seal on a pull request, and its looks. */
interface ReviewSealText {
  /** The pull request, for a screen reader. */
  pullRequest: string
  /** What the seal's looks are chosen with. */
  look: string
  styles: Record<'ring' | 'wax' | 'colophon', string>
  /** What goes out while it is off. */
  alone: string
}

const reviewSeal: ReviewSealText = {
  pullRequest: 'A pull request as GitHub shows it',
  look: 'Seal',
  styles: { ring: 'Ring', wax: 'Wax', colophon: 'Colophon' },
  alone: 'Pull requests go out with only their description.',
}

/** DiffersLine: the projects whose own value differs from what new projects start with. */
interface DiffersLineText {
  /** One project and its value: fnt: Off. */
  differs: (name: string, value: string) => string
  /** The first projects by name, and how many more: fnt, althar and 6 more. */
  many: (names: readonly string[], more: number) => string
  use: string
  using: string
  retry: string
}

const differsLine: DiffersLineText = {
  differs: (name, value) => `${name}: ${value}`,
  many: (names, more) => `${list(names, 'unit')} and ${number(more)} more`,
  use: 'Use this in every project',
  using: 'Using it in every project…',
  retry: 'Try again',
}

/** RoundsPreview: what a task's review may take, as a picture. */
interface RoundsPreviewText {
  /** What it is, for a screen reader. */
  label: string
  title: string
  upTo: (rounds: 1 | 2 | 3 | 5) => string
  out: Record<'settled' | 'ask', string>
}

const roundsPreview: RoundsPreviewText = {
  label: 'Rounds of review',
  title: 'Review',
  // A review, and the one check of its fixes that may follow it: a fix is never reviewed again in whole.
  upTo: (n) => (n === 2 ? 'a review, and one check of its fixes' : plural(n, { one: 'one review', other: `up to ${number(n)} rounds` })),
  out: { settled: 'Goes on, once every finding is settled', ask: 'Asks you' },
}

/** PlanPreview: a proposed plan as the thread shows it. */
interface PlanPreviewText {
  /** What it is, for a screen reader. */
  label: string
  task: (task: string) => string
  startsIn: (seconds: number) => string
  started: string
  hold: string
  startNow: string
}

const planPreview: PlanPreviewText = {
  label: 'A plan as the thread shows it',
  task: (task) => `Task ${task}`,
  startsIn: (n) => `Starts in ${n}s`,
  started: 'Started',
  hold: 'Hold',
  startNow: 'Start now',
}

/** PullRequestPreview: the pull request a finished task opens, as GitHub shows it. */
interface PullRequestPreviewText {
  /** What it is, for a screen reader. */
  pullRequest: string
  branch: string
  draft: string
  open: string
  /** Who opened it wants what: balazs wants to merge 3 commits into main from the task's branch. */
  wants: <T>(author: string, commits: number, base: T, branch: T) => ReadonlyArray<T | string>
  /** The line for a branch pushed with no pull request yet, after the branch. */
  pushed: <T>(branch: T, when: string) => ReadonlyArray<T | string>
  compare: string
  screenshots: string
  status: Record<'todo' | 'progress' | 'review', string>
}

const pullRequestPreview: PullRequestPreviewText = {
  pullRequest: 'A pull request as GitHub shows it',
  branch: 'A branch as GitHub shows it',
  draft: 'Draft',
  open: 'Open',
  wants: <T>(author: string, commits: number, base: T, branch: T) => [
    `${author} wants to merge ${plural(commits, { one: '1 commit', other: `${number(commits)} commits` })} into `,
    base,
    ' from ',
    branch,
  ],
  pushed: <T>(branch: T, when: string) => [branch, ` had recent pushes ${when}`],
  compare: 'Compare & pull request',
  screenshots: 'Screenshots from the task',
  status: { todo: 'Todo', progress: 'In Progress', review: 'In Review' },
}

/** The one task the previews show, where there is no real one to show: its plan and the pull request it opens. */
const taskPreviewSample = {
  title: 'Retry the checkout call with backoff',
  /** The plan's steps. */
  build: 'Wrap the upstream call in a jittered retry',
  test: 'Test 502, 503 and a timeout',
  review: 'Review',
  /** The start of the pull request's description. */
  body: 'The checkout call failed the whole order on one dropped connection. It now retries with jittered backoff, three tries at most.',
  /** How long ago its branch was pushed. */
  pushed: '2 minutes ago',
}

export const previews = { reviewSeal, differsLine, roundsPreview, planPreview, pullRequestPreview, taskPreviewSample }
