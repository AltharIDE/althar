/* @althar/ui/foundations: the vocabularies several parts share, and what this computer is called. */

/** What this computer is called, by the system Althar runs on. */
interface DeviceWords {
  /** this Mac, this PC, this computer */
  readonly this: string
  /** This Mac, as a title */
  readonly This: string
  /** the Mac, the PC, the computer */
  readonly the: string
  /** Where an app's icon carries a count, where the system has one: the Dock, Linux's launcher; Windows has none. */
  readonly count: string | null
  /** The system's file manager: Finder, File Explorer, Files. */
  readonly files: string
  /** What keeps sign-ins sealed: keychain, sign-in store, keyring. */
  readonly keychain: string
}

const devices: Record<'mac' | 'windows' | 'linux', DeviceWords> = {
  mac: { this: 'this Mac', This: 'This Mac', the: 'the Mac', count: 'the Dock icon', files: 'Finder', keychain: 'keychain' },
  windows: { this: 'this PC', This: 'This PC', the: 'the PC', count: null, files: 'File Explorer', keychain: 'sign-in store' },
  linux: {
    this: 'this computer',
    This: 'This computer',
    the: 'the computer',
    count: 'the launcher icon',
    files: 'Files',
    keychain: 'keyring',
  },
}

/** A choice several parts offer: its name, and what choosing it means, in a line. */
interface ChoiceWords {
  title: string
  note: string
}

/** Who answers a step's permission requests in a project. */
const permissionPolicy: Record<'rules' | 'coordinator' | 'all' | 'ask', ChoiceWords> = {
  rules: {
    title: 'Allow, except what you keep',
    note: '“Always ask me” waits for you; “Never” is refused.',
  },
  coordinator: {
    title: 'The coordinator decides',
    note: 'What it can’t decide waits for you.',
  },
  all: { title: 'Allow everything', note: 'Nothing asks.' },
  ask: { title: 'Ask me', note: 'Anything no rule covers waits for you.' },
}

/** How review findings reach you. `short` is the same, inside a sentence. */
const findingsReach: Record<'stuck' | 'all' | 'learn', ChoiceWords & { short: string }> = {
  stuck: {
    title: 'Only when the lead can’t settle one',
    note: 'The lead fixes or sets aside the rest, and says why',
    short: 'only when the lead can’t settle one',
  },
  all: {
    title: 'Every finding, before the lead acts',
    note: 'The lead waits for your pass over the list',
    short: 'every finding, before the lead acts',
  },
  learn: {
    title: 'Every finding at first, then fewer',
    note: 'Asks less as you agree with the lead’s calls',
    short: 'every finding at first, then fewer',
  },
}

/** What a task does with its work when it is done. `short` names it where there is little room. */
const taskEnd: Record<'draft' | 'ready' | 'none', ChoiceWords & { short: string }> = {
  draft: { title: 'Open a draft PR', note: 'CI runs on it; you mark it ready', short: 'Draft PR' },
  ready: { title: 'Open a PR for review', note: 'Requests the usual reviewers', short: 'PR for review' },
  none: { title: 'Push the branch only', note: 'No PR; you open it when you want one', short: 'Push branch' },
}

/** The last of those: the work stays on this computer, named as `devices` names it: this Mac. */
const taskKeptHere = (thisDevice: string): ChoiceWords & { short: string } => ({
  title: `Keep it on ${thisDevice}`,
  note: 'Nothing pushed; you push it when you want',
  short: `On ${thisDevice}`,
})

/** What happens to a task when its account runs out of usage. */
const limitPolicy: Record<'move' | 'wait' | 'ask', ChoiceWords> = {
  move: {
    title: 'Move to the strongest model with usage left',
    note: 'Keeps the step until it ends',
  },
  wait: { title: 'Wait for the reset', note: 'Resumes on its own' },
  ask: { title: 'Ask me', note: 'With the models that have usage left' },
}

/** A repository's role, as a choice names it. */
const repositoryRole: Record<'service' | 'frontend' | 'infrastructure' | 'library' | 'docs' | 'other', string> = {
  service: 'Service',
  frontend: 'Frontend',
  infrastructure: 'Infrastructure',
  library: 'Library',
  docs: 'Docs',
  other: 'Other',
}

/** How a task another waits for stands, in a word or two, as a row's end says it. */
const blockerStands: Record<'planned' | 'working' | 'stuck' | 'review' | 'merged' | 'abandoned', string> = {
  planned: 'Not started',
  working: 'Working',
  stuck: 'Stuck',
  review: 'In review',
  merged: 'Merged',
  abandoned: 'Abandoned',
}

/** Where a task stands, in a word, as its card says it (docs/glossary.md). `you` is a task that waits on the person. */
const taskStatus: Record<'running' | 'you' | 'done' | 'paused' | 'queued' | 'stopped', string> = {
  running: 'Running',
  you: 'Needs you',
  done: 'Done',
  paused: 'Paused',
  queued: 'Waiting',
  stopped: 'Stopped',
}

/** Stopped, saying it was the person who stopped it. */
const stoppedByYou = 'Stopped by you'

/** The board's lanes by name. Running and Needs you are the words of the tasks in them. */
const boardLane: Record<'next' | 'running' | 'you' | 'settled', string> = {
  next: 'Up next',
  running: taskStatus.running,
  you: taskStatus.you,
  settled: 'Settled',
}

export const foundations = {
  devices,
  permissionPolicy,
  findingsReach,
  taskEnd,
  taskKeptHere,
  limitPolicy,
  repositoryRole,
  blockerStands,
  taskStatus,
  stoppedByYou,
  boardLane,
}
