/* Automations: the tab, and each automation’s page. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** Automations: a project’s Automations tab. */
interface AutomationsText {
  title: string
  new: string
  more: string
  pauseAll: string
  resumeAll: string
  /** Every automation is paused: the band's title, and what it means. */
  allPaused: string
  allPausedNote: string
  /** Where they run, while Althar isn't opened at login. */
  where: string
  atLogin: string
  /** Their groups by what starts them, each with how many are in it. */
  groups: { time: string; pullRequests: string }
  /** None yet: what they are for. */
  emptyTitle: string
  /** The few to start from. */
  starters: string
  /** Beside New automation: what to say to the coordinator instead. */
  empty: <T>(example: T) => Array<T | string>
  example: string
  /** Its last run's line, where it hasn't run. */
  never: string
  /** The marks' name. */
  marks: (n: number) => string
  /** A mark's words. */
  mark: (at: string, words: string) => string
}

export const automations: AutomationsText = {
  title: 'Automations',
  new: 'New automation',
  more: 'More',
  pauseAll: 'Pause all automations',
  resumeAll: 'Resume all',
  allPaused: 'Every automation is paused',
  allPausedNote: 'Runs under way finish.',
  where: 'Only while Althar is open.',
  atLogin: 'Open Althar at login',
  groups: { time: 'On a schedule', pullRequests: 'When a pull request opens' },
  emptyTitle: 'Nothing runs by itself yet',
  starters: 'Start from one of these',
  empty: (example) => ['or ask the coordinator, as in ', example],
  example: '“every weekday at 9, review the new pull requests”',
  never: 'Hasn’t run yet',
  marks: (n) => plural(n, { one: 'Its last run', other: `Its last ${number(n)} runs` }),
  mark: (at, words) => `${at} · ${words}`,
}

/** AutomationPage: an automation’s own page. */
interface AutomationPageText {
  back: string
  name: string
  namePlaceholder: string
  nameMissing: string
  runNow: string
  openRun: string
  tryOnce: string
  /** Keeps a new one, off. */
  save: string
  turnOn: string
  /** The on/off switch's name. */
  on: string
  more: string
  rename: string
  delete: string
  deleteTitle: (name: string) => string
  deleteNote: string
  deleteConfirm: string
  cancel: string
  /** The band, when it paused itself: the reason follows. */
  pausedItself: string
  runItNow: string
  turnBackOn: string
  does: string
  doesNote: string
  limits: string
  runs: string
  noRuns: string
  /** What came of a run, said with its row to a screen reader. */
  said: Readonly<Record<'starting' | 'running' | 'needs-you' | 'made' | 'nothing' | 'failed' | 'missed' | 'skipped', string>>
}

export const automationPage: AutomationPageText = {
  back: 'Automations',
  name: 'Name',
  namePlaceholder: 'Name it',
  nameMissing: 'Give it a name first',
  runNow: 'Run now',
  openRun: 'Open run',
  tryOnce: 'Try it once now',
  save: 'Save',
  turnOn: 'Turn on',
  on: 'On',
  more: 'More',
  rename: 'Rename',
  delete: 'Delete…',
  deleteTitle: (name) => `Delete ${name}?`,
  deleteNote: 'The tasks its runs made stay.',
  deleteConfirm: 'Delete',
  cancel: 'Cancel',
  pausedItself: 'It paused itself.',
  runItNow: 'Run it now',
  turnBackOn: 'Turn it back on',
  does: 'What it does',
  doesNote: 'Changes apply to future runs.',
  limits: 'Limits',
  runs: 'Runs',
  noRuns: 'No runs yet.',
  said: {
    starting: 'Starting',
    running: 'Running',
    'needs-you': 'Needs you',
    made: 'Made something',
    nothing: 'Nothing to do',
    failed: 'Failed',
    missed: 'Missed',
    skipped: 'Skipped',
  },
}
