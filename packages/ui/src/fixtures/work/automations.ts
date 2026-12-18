import { AutomationRunState } from '../../foundations/vocabulary'
import type { AutomationRunRow } from '../../screens/Automations/AutomationPage'
import type { AutomationStarter, AutomationTile } from '../../screens/Automations/Automations'

/* Kestrel's automations, as the Automations tab and their pages show them: a good morning, and one that paused itself. */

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

/** One that runs as pull requests come in, a review of each, found within a few minutes: no next time, it watches. */
export const AS_THEY_COME: AutomationTile = {
  id: 'auto_coming',
  name: 'Review as they come',
  when: 'Every pull request',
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

export const AUTOMATIONS: readonly AutomationTile[] = [WEEKLY_E2E, MORNING_REVIEW, NIGHTLY_BUMP, CHANGELOG, PROPOSED, AS_THEY_COME]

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
    name: 'Review pull requests as they come in',
    when: 'As pull requests come in',
    trigger: 'pullRequests',
    prompt:
      'Review each new pull request: what it changes, what could break, and what it leaves out, such as tests or docs. Keep to what matters.',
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
