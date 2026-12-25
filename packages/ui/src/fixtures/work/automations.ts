import type { AutomationStart } from '../../coordinator/AutomationCard/AutomationWhen'
import { AutomationRunState } from '../../foundations/vocabulary'
import type { AutomationRunRow } from '../../screens/Automations/AutomationPage'
import type { AutomationStarter, AutomationTile } from '../../screens/Automations/Automations'

/* Kestrel's automations, as the Automations tab and their pages show them: a good morning, at times and as things happen, and one that paused itself. */

const run = (id: string, state: AutomationRunState, at: string, words: string) => ({ id, state, at, words })

export const MORNING_REVIEW: AutomationTile = {
  id: 'auto_review',
  name: 'Morning review',
  when: 'Every weekday at 9:00',
  standing: 'Next tomorrow 9:00',
  tone: 'quiet',
  paused: false,
  prompt: 'Review the pull requests opened since yesterday by anyone but me, and draft a review of each for me to post.',
  runs: [
    run('o1', AutomationRunState.Made, 'Today 9:00', 'Review #264'),
    run('o2', AutomationRunState.Made, 'Mon 9:00', 'Review #262'),
    run('o3', AutomationRunState.Nothing, 'Fri 9:00', 'No new pull requests'),
    run('o4', AutomationRunState.Made, 'Thu 9:00', 'Review #259'),
    run('o5', AutomationRunState.Missed, 'Wed 9:00', 'Missed while the Mac slept'),
    run('o6', AutomationRunState.Made, 'Tue 9:00', 'Review #255'),
    run('o7', AutomationRunState.Nothing, 'Mon 9:00', 'No new pull requests'),
  ],
}

export const NIGHTLY_BUMP: AutomationTile = {
  id: 'auto_bump',
  name: 'Nightly bump',
  when: 'Every night at 2:00',
  standing: 'Running since 9:21',
  tone: 'live',
  paused: false,
  prompt: 'Bump the dependencies that have a patch or minor release, run the tests, and open a draft pull request if they pass.',
  runs: [
    run('b1', AutomationRunState.Running, 'Today 9:21', 'Running · Bump the dependencies'),
    run('b2', AutomationRunState.Made, 'Today 2:00', 'Bump zod to 4.2.1'),
    run('b3', AutomationRunState.Nothing, 'Mon 2:00', 'Nothing to bump'),
  ],
}

export const WEEKLY_E2E: AutomationTile = {
  id: 'auto_e2e',
  name: 'Sunday end-to-end',
  when: 'Every Sunday at 22:00',
  standing: 'Paused itself',
  tone: 'yours',
  paused: true,
  prompt: 'Run the whole end-to-end suite and tell me what failed.',
  why: 'Failed three Sundays running: its end-to-end run stops when the Mac sleeps.',
  runs: [
    run('e1', AutomationRunState.Failed, '19 Oct 22:00', 'Stopped when the Mac slept'),
    run('e2', AutomationRunState.Failed, '12 Oct 22:00', 'Stopped when the Mac slept'),
    run('e3', AutomationRunState.Failed, '5 Oct 22:00', 'Stopped when the Mac slept'),
    run('e4', AutomationRunState.Made, '28 Sep 22:00', 'Two flaky specs'),
  ],
}

export const CHANGELOG: AutomationTile = {
  id: 'auto_changelog',
  name: 'Friday changelog',
  when: 'Every Friday at 16:00',
  standing: 'Paused',
  tone: 'paused',
  paused: true,
  prompt: 'Write up what merged this week as a changelog entry, in our usual voice.',
  runs: [run('c1', AutomationRunState.Skipped, '17 Oct 16:00', 'Skipped: its last run was still going')],
}

export const PROPOSED: AutomationTile = {
  id: 'auto_new',
  name: 'Flaky sweep',
  when: 'Every Monday at 9:00',
  standing: 'Off until you turn it on',
  tone: 'quiet',
  paused: false,
  prompt: 'Find the tests that failed and then passed on main this week, and open a draft pull request that fixes the worst one.',
  runs: [],
}

/** One that runs as each pull request opens, a review of each: no next time, it watches. */
export const AS_THEY_COME: AutomationTile = {
  id: 'auto_coming',
  name: 'Review each pull request',
  when: 'When a pull request opens',
  trigger: 'pullRequests',
  standing: 'Watching',
  tone: 'quiet',
  paused: false,
  prompt: 'Review each new pull request: what it changes, what could break, and what it leaves out, such as tests or docs.',
  runs: [
    run('p1', AutomationRunState.Made, 'Today 11:42', 'Review #271'),
    run('p2', AutomationRunState.Made, 'Today 10:05', 'Review #270'),
    run('p3', AutomationRunState.Made, 'Yesterday 16:31', 'Review #268'),
  ],
}

/** One that runs as the default branch's checks fail: a task that fixes them. */
export const FIX_MAIN: AutomationTile = {
  id: 'auto_main',
  name: 'Fix failing checks',
  when: 'When the default branch’s checks fail',
  trigger: 'branch',
  standing: 'Watching',
  tone: 'quiet',
  paused: false,
  prompt: 'Find why the checks failed at the default branch’s latest commit, fix what is in the code, and open a draft pull request.',
  runs: [run('m1', AutomationRunState.Made, 'Mon 14:12', 'Fix the flaky refund test')],
}

/** One that runs as an issue is labelled: a look at each bug. */
export const BUGS: AutomationTile = {
  id: 'auto_bugs',
  name: 'Look into new bugs',
  when: 'When an issue is labelled “bug”',
  trigger: 'issues',
  standing: 'Running since 11:58',
  tone: 'live',
  paused: false,
  prompt: 'Reproduce the bug the issue reports and find where it comes from. If the fix is small and clear, make it with a test.',
  runs: [
    run('g1', AutomationRunState.Running, 'Today 11:58', 'Running · Refund total rounds down'),
    run('g2', AutomationRunState.Made, 'Yesterday 15:20', 'Fix the empty cart badge'),
    run('g3', AutomationRunState.Nothing, 'Thu 10:02', 'Couldn’t reproduce it'),
  ],
}

/** As the tab lists them: the one that paused itself first, then the rest, at a time or as something happens, mixed. */
export const AUTOMATIONS: readonly AutomationTile[] = [
  WEEKLY_E2E,
  MORNING_REVIEW,
  AS_THEY_COME,
  NIGHTLY_BUMP,
  FIX_MAIN,
  BUGS,
  CHANGELOG,
  PROPOSED,
]

/** Every one of them, once all are paused: each quiet, but the one that paused itself, which still waits on you. */
export const ALL_PAUSED: readonly AutomationTile[] = AUTOMATIONS.map((one) =>
  one.tone === 'yours' || one.standing === 'Off until you turn it on' ? one : { ...one, tone: 'paused', paused: true, standing: 'Paused' },
)

/** The few the tab offers while there are none, as the desktop app does. */
export const STARTERS: readonly AutomationStarter[] = [
  {
    id: 'dependencies',
    name: 'Nightly dependency check',
    when: 'Every night at 2:00',
    prompt:
      'Check the dependencies for new releases and security advisories. Where an update is safe, make it and run the tests; if they pass, open a draft pull request, and say what you left and why.',
  },
  {
    id: 'reviews',
    name: 'Review pull requests that ask for my review',
    when: 'When a pull request opens',
    trigger: 'pullRequests',
    prompt:
      'Review each new pull request: what it changes, what could break, and what it leaves out, such as tests or docs. Keep to what matters.',
  },
  {
    id: 'checks',
    name: 'Fix failing checks',
    when: 'When the default branch’s checks fail',
    trigger: 'branch',
    prompt:
      'Find why the checks failed at the default branch’s latest commit. If it’s in the code, fix it and open a draft pull request; if it’s flaky or outside the code, say so.',
  },
  {
    id: 'bugs',
    name: 'Look into new bugs',
    when: 'When an issue is labelled “bug”',
    trigger: 'issues',
    prompt:
      'Reproduce the bug the issue reports and find where it comes from. If the fix is small and clear, make it with a test and open a draft pull request; otherwise, say what you found.',
  },
  {
    id: 'issues',
    name: 'Triage new issues',
    when: 'Every weekday at 9:00',
    prompt:
      'Read the issues opened since the last run. For each, say what it is about, how big it looks and where in the code it lands, and flag any that need me today.',
  },
]

/** The morning review's runs, as its page lists them: each with a task opens it. */
export const REVIEW_RUNS: readonly AutomationRunRow[] = [
  ...MORNING_REVIEW.runs.map((one) => ({ ...one, opens: one.state === AutomationRunState.Made })),
  { ...run('o8', AutomationRunState.Failed, '13 Oct 9:00', 'GitHub didn’t answer'), opens: false },
  { ...run('o9', AutomationRunState.Starting, '10 Oct 9:00', 'Starting'), opens: false },
]

/** The times the When menu offers. */
export const TIMES = [
  { value: 'weekdays', label: 'Every weekday at 9:00' },
  { value: 'daily', label: 'Every day at 9:00' },
  { value: 'monday', label: 'Every Monday at 9:00' },
  { value: 'friday', label: 'Every Friday at 16:00' },
  { value: 'nightly', label: 'Every night at 2:00' },
  { value: 'hourly', label: 'Every hour' },
]

/** What can start it: a time, or what something happens to, each with its own; one event asks for a label. */
export const startsOf = (times: AutomationStart['choices'] = TIMES): readonly AutomationStart[] => [
  { value: 'time', label: 'On a schedule', timed: true, choices: times },
  {
    value: 'pullRequest',
    label: 'A pull request',
    choices: [
      { value: 'pullRequestOpened', label: 'opens' },
      { value: 'reviewRequested', label: 'asks for my review' },
      { value: 'pullRequestPushed', label: 'gets new commits' },
      { value: 'checksFailed', label: 'has failing checks' },
      { value: 'pullRequestConflicted', label: 'has conflicts' },
      { value: 'pullRequestApproved', label: 'is approved' },
      { value: 'changesRequested', label: 'has changes requested' },
      { value: 'pullRequestCommented', label: 'gets a comment' },
      { value: 'mentioned', label: 'mentions me' },
      { value: 'pullRequestMerged', label: 'merges' },
      { value: 'pullRequestClosed', label: 'closes unmerged' },
    ],
  },
  {
    value: 'branch',
    label: 'The default branch',
    choices: [
      { value: 'branchPushed', label: 'gets new commits' },
      { value: 'branchChecksFailed', label: 'has failing checks' },
    ],
  },
  {
    value: 'issue',
    label: 'An issue',
    choices: [
      { value: 'issueOpened', label: 'opens' },
      { value: 'issueAssigned', label: 'is assigned to me' },
      { value: 'issueLabeled', label: 'gets a label', asks: 'label' },
    ],
  },
]
/** How a label is compared, and a filter. */
export const LABEL_MATCHES = [
  { value: 'is', label: 'is' },
  { value: 'contains', label: 'contains' },
  { value: 'matches', label: 'matches regex', pattern: '^(fix|feat)' },
]
export const MATCHES = [
  { value: 'contains', label: 'contains' },
  { value: 'excludes', label: 'doesn’t contain' },
  { value: 'is', label: 'is' },
  { value: 'isNot', label: 'isn’t' },
  { value: 'matches', label: 'matches regex', pattern: '^(fix|feat)' },
]
/** What of a pull request a filter compares. */
export const FIELDS = [
  { value: 'title', label: 'Title' },
  { value: 'author', label: 'Author' },
  { value: 'source', label: 'Branch' },
  { value: 'target', label: 'Target branch' },
]
