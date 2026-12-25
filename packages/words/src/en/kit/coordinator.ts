/* @althar/ui/coordinator: the coordinator’s cards. */

import { formats } from '../../formats'

const { number, plural } = formats('en-GB')

/* ---- an aside on Scratch ------------------------------------------------------------------- */

type AsideState = 'running' | 'yours' | 'waiting' | 'paused' | 'ready' | 'kept' | 'failed' | 'stopped'

interface AsideCardText {
  kicker: string
  state: Record<AsideState, string>
  open: string
  answer: string
  /** Its result while it has none to say: failed, with nothing from its lead. */
  noResult: Record<AsideState, string | undefined>
}

const asideCard: AsideCardText = {
  kicker: 'Aside on Scratch',
  state: {
    running: 'Running',
    yours: 'Needs you',
    waiting: 'Waiting',
    paused: 'Paused',
    ready: 'Ready',
    kept: 'Kept for later',
    failed: 'Failed',
    stopped: 'Stopped',
  },
  open: 'Open aside',
  answer: 'Answer',
  noResult: {
    running: undefined,
    yours: undefined,
    waiting: undefined,
    paused: undefined,
    ready: undefined,
    kept: undefined,
    failed: 'It ended before it finished. Open it to try again.',
    stopped: undefined,
  },
}

/* ---- an automation ------------------------------------------------------------------------- */

interface AutomationCardText {
  /** What it is, and whose: Automation · Kestrel, or Automation, changed · Kestrel. */
  kicker: (project: string, changed: boolean) => string
  promptLabel: string
  /** In the prompt's place while it says nothing yet. */
  promptPlaceholder: string
  /** Under the prompt, where it says nothing and must. */
  promptMissing: string
  edit: string
  done: string
  when: string
  lead: string
  review: string
  ends: string
  /** The menus' names: what starts it, which of its times or events, and what each run ends in. */
  startMenu: string
  whenMenu: string
  endsMenu: string
  /** The When menu's item after its times, and what it says while they are set: days and a time of the person's own. */
  another: string
  days: string
  /** The When menu's other last item: a day of the month, or the nth weekday of it, and a time. */
  monthly: string
  /** Monthly's two ways to say the day, its pickers' names, and "at" between them and the time. */
  byDay: string
  byWeekday: string
  monthBy: string
  monthDay: string
  monthNth: string
  monthWeekday: string
  /** Day 1 to 31 as a month's day picker says it ("1st", "22nd"), and -1 as "Last day". */
  dayOfMonth: (day: number) => string
  /** The nth weekday's choices, in order: first to fourth, then last. */
  nths: readonly string[]
  /** A day some months don't have, said where it is chosen and on the card that sets it. */
  shortMonth: (day: number) => string
  /** Under the time, where Done is pressed with none. */
  noTime: string
  /** Each day's toggle, from Monday, and its whole name. */
  dayShort: readonly string[]
  dayNames: readonly string[]
  at: string
  time: string
  set: string
  cancel: string
  noDays: string
  /** Turned on while a time was still being set. */
  unset: string
  /** A label asked for beside the event that is on one: its field's name, and what it lacks. */
  label: string
  noLabel: string
  /** What narrows the event it runs on: the row's name, what it says with no filter, and the way to add one. */
  only: string
  anything: string
  addFilter: string
  /** Before each filter after the first. */
  and: string
  /** A filter's parts, by name: which field, how it is compared, what with, and taking it away. */
  field: string
  compared: (name: string) => string
  filterText: string
  noFilter: string
  removeFilter: (name: string) => string
  /** When's note: when it runs next. */
  next: (next: string) => string
  /** When it runs next without the time When already says: “tonight at 2:00” under “Every night at 2:00” is “tonight”. */
  untimed: (next: string, when: string) => string
  /** Said before an old value, struck through, to a screen reader. */
  was: string
  none: string
  addReviewer: string
  skip: string
  leadOwner: string
  reviewOwner: string
  /** The foot, proposed: nothing runs yet. */
  proposed: string
  /** The foot, changed while on: from when the change holds, where that is known. */
  holds: (next: string | null) => string
  /** The foot, changed in a way that needs turning on again. */
  again: string
  limits: string
  hideLimits: string
  tryOnce: string
  turnOn: string
  /** The button on a changed card: the automation exists, so it is updated. */
  update: string
  undo: string
  open: string
}

const automationCard: AutomationCardText = {
  kicker: (project, changed) => `Automation${changed ? ', changed' : ''} · ${project}`,
  promptLabel: 'What each run is asked',
  promptPlaceholder: 'What should each run do?',
  promptMissing: 'Say what each run should do first.',
  edit: 'Edit',
  done: 'Done',
  when: 'When',
  lead: 'Lead',
  review: 'Review',
  ends: 'Ends in',
  startMenu: 'What starts it',
  whenMenu: 'When it runs',
  endsMenu: 'What each run ends in',
  another: 'Another time…',
  days: 'Days',
  monthly: 'Monthly…',
  byDay: 'Day of the month',
  byWeekday: 'Weekday',
  monthBy: 'Which day of the month',
  monthDay: 'Day of the month',
  monthNth: 'Which weekday of the month',
  monthWeekday: 'Weekday',
  dayOfMonth: (day) => {
    if (day === -1) return 'Last day'
    const tail = day % 100
    const suffix = tail >= 11 && tail <= 13 ? 'th' : (['th', 'st', 'nd', 'rd'][day % 10] ?? 'th')
    return `${day}${suffix}`
  },
  nths: ['First', 'Second', 'Third', 'Fourth', 'Last'],
  shortMonth: (day) => `A month without a ${day}${day === 31 ? 'st' : 'th'} runs on its last day.`,
  noTime: 'Set a time first',
  dayShort: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'],
  dayNames: ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'],
  at: 'at',
  time: 'Time',
  set: 'Done',
  cancel: 'Cancel',
  noDays: 'Pick a day first',
  label: 'Label',
  unset: 'Press Done to set this time, or Cancel',
  noLabel: 'Name a label first',
  only: 'Only if',
  anything: 'Any',
  addFilter: 'Add a filter',
  and: 'and',
  field: 'Filter by',
  compared: (name) => `How ${name} is compared`,
  filterText: 'Text',
  noFilter: 'Type something to compare with, or remove this filter',
  removeFilter: (name) => `Remove the ${name} filter`,
  next: (next) => `next ${next}`,
  untimed: (next, when) => {
    const at = / at \d{1,2}:\d{2}$/.exec(next)?.[0]
    return at !== undefined && when.endsWith(at) ? next.slice(0, -at.length) : next
  },
  was: 'was',
  none: 'None',
  addReviewer: 'Add a reviewer',
  skip: 'Skip',
  leadOwner: 'Lead for each run',
  reviewOwner: 'Reviewer for each run',
  proposed: 'Off',
  holds: (next) => (next === null ? 'Holds from its next run.' : `Holds from its next run, ${next}.`),
  again: 'Off until you update it',
  limits: 'Its limits',
  hideLimits: 'Hide its limits',
  tryOnce: 'Try it once now',
  turnOn: 'Turn on',
  update: 'Update',
  undo: 'Undo',
  open: 'Open in Automations',
}

interface AutomationNoteText {
  /** After its name: it is on, and when it runs next where that is known. */
  on: <T>(name: T, next: string | null) => ReadonlyArray<T | string>
  paused: <T>(name: T) => ReadonlyArray<T | string>
  deleted: <T>(name: T) => ReadonlyArray<T | string>
  open: string
  turnOff: string
  turnOn: string
}

const automationNote: AutomationNoteText = {
  on: (name, next) => [name, next === null ? ' is on.' : ` is on. It runs next ${next}.`],
  paused: (name) => [name, ' is paused.'],
  deleted: (name) => [name, ' was deleted.'],
  open: 'Open in Automations',
  turnOff: 'Turn off',
  turnOn: 'Turn on',
}

interface AutomationAskText {
  kicker: (project: string) => string
  resume: <T>(name: T) => ReadonlyArray<T | string>
  run: <T>(name: T) => ReadonlyArray<T | string>
  resumeButton: string
  runButton: string
  resumed: string
  started: string
}

const automationAsk: AutomationAskText = {
  kicker: (project) => `Automation · ${project}`,
  resume: (name) => ['Resume ', name, '?'],
  run: (name) => ['Run ', name, ' now?'],
  resumeButton: 'Resume',
  runButton: 'Run now',
  resumed: 'Resumed.',
  started: 'Started a run.',
}

/* ---- issues -------------------------------------------------------------------------------- */

interface IssueText {
  /** For the link, after the title: where it opens. */
  opensIn: (source: string) => string
  unread: string
  connect: (source: string) => string
}

const issue: IssueText = {
  opensIn: (source) => `, opens in ${source} in a new tab`,
  unread: 'Couldn’t read this issue',
  connect: (source) => `Connect ${source}`,
}

interface IssuePartText {
  /** The choice's name, for the issue's key: What merging does to KES-231. */
  label: (id: string) => string
  /** The task does all of it: its merge closes the issue. */
  closes: string
  /** The task does part of it: its merge says what landed and leaves the issue open. */
  part: string
}

const issuePart: IssuePartText = {
  label: (id) => `What merging does to ${id}`,
  closes: 'Closes it',
  part: 'Part of it',
}

/** One thing changed on an issue, as far as its words read it. */
type IssueChange =
  | {
      field:
        | 'status'
        | 'close'
        | 'priority'
        | 'assignee'
        | 'project'
        | 'milestone'
        | 'cycle'
        | 'parent'
        | 'estimate'
        | 'type'
        | 'components'
        | 'due'
        | 'title'
        | 'description'
        | 'comment'
        | 'link'
      /** What it changes to (null for none); the comment's text; the link. */
      to: string | null
    }
  | { field: 'labels' | 'assignees'; add: readonly string[]; remove: readonly string[] }

interface IssueChangesText {
  /** What it is and where: Issue changes · Linear. */
  kicker: (sources: readonly string[]) => string
  /** A change, as what it changes and what to: [Status, Done], [Labels, +perf −bug], [Close, null]. */
  parts: (change: IssueChange) => readonly [string, string | null]
  /** A change, in a few words: Status → Done, Labels +perf −bug; a status or a close from where it stood, In Progress → Done. */
  change: (change: IssueChange, from?: string | null, became?: string | null) => string
  /** An issue's changes in a row, once folded to a line. */
  changes: (changes: readonly string[]) => string
  /** Where a closed issue goes, before its tracker says. */
  closedTo: string
  applying: string
  /** Beside the buttons, where not all of it applied. */
  failed: string
  /** On an issue that applied, while others didn't. */
  appliedOne: string
  discard: string
  apply: string
  applyAgain: string
  /** Applies this one, and has every later change to an issue made at once, without a card. */
  alwaysAtOnce: string
  /** On changes made at once: have each later one wait on a card again. */
  alwaysAsk: string
  /** Before the issues, where the change isn't a status moving from one place to another; none where it is. */
  changed: string
  commented: string
  linked: string
  discarded: string
  /** Read after a link that opens a new tab. */
  newTab: string
}

const CHANGE_PARTS = {
  status: (to: string | null) => ['Status', to ?? 'none'],
  close: () => ['Close', null],
  priority: (to: string | null) => ['Priority', to ?? 'none'],
  assignee: (to: string | null) => (to === null ? ['Unassign', null] : ['Assignee', to]),
  project: (to: string | null) => (to === null ? ['Out of its project', null] : ['Project', to]),
  milestone: (to: string | null) => (to === null ? ['Out of its milestone', null] : ['Milestone', to]),
  cycle: (to: string | null) => (to === null ? ['Out of its cycle', null] : ['Cycle', to]),
  parent: (to: string | null) => (to === null ? ['Out of its parent', null] : ['Part of', to]),
  estimate: (to: string | null) => ['Estimate', to ?? 'none'],
  type: (to: string | null) => ['Type', to ?? 'none'],
  components: (to: string | null) => ['Components', to === null || to === '' ? 'none' : to],
  due: (to: string | null) => (to === null ? ['No due date', null] : ['Due', to]),
  title: (to: string | null) => ['Title', `“${to ?? ''}”`],
  description: () => ['New description', null],
  comment: () => ['Comment', null],
  link: () => ['Link the pull request', null],
} satisfies Record<string, (to: string | null) => readonly [string, string | null]>

const partsOf = (change: IssueChange): readonly [string, string | null] =>
  'add' in change
    ? [
        change.field === 'labels' ? 'Labels' : 'Assignees',
        [...change.add.map((one) => `+${one}`), ...change.remove.map((one) => `−${one}`)].join(' '),
      ]
    : CHANGE_PARTS[change.field](change.to)

const CLOSED_TO = 'Done'

const issueChanges: IssueChangesText = {
  kicker: (sources) => (sources.length === 0 ? 'Issue changes' : `Issue changes · ${sources.join(', ')}`),
  parts: partsOf,
  change: (change, from, became) => {
    if (from && (change.field === 'status' || change.field === 'close'))
      return `${from} → ${change.field === 'close' ? (became ?? CLOSED_TO) : (change.to ?? 'none')}`
    const [what, to] = partsOf(change)
    return to === null ? what : `${what}${change.field === 'labels' || change.field === 'assignees' ? ' ' : ' → '}${to}`
  },
  changes: (changes) => changes.join(', '),
  closedTo: CLOSED_TO,
  applying: 'Applying…',
  failed: 'Not all of it applied.',
  appliedOne: 'Applied',
  discard: 'Discard',
  apply: 'Apply',
  applyAgain: 'Apply again',
  alwaysAtOnce: 'Always change at once',
  alwaysAsk: 'Always ask first',
  changed: 'Changed',
  commented: 'Commented on',
  linked: 'Linked the pull request to',
  discarded: 'Issue changes discarded',
  newTab: '(opens in a new tab)',
}

interface IssueDraftText {
  /** What it is and where it goes: Issue draft · Linear · Kestrel. */
  kicker: (source: string, container: string) => string
  /** The labels, as quiet text. */
  labelled: (labels: readonly string[]) => string
  /** Files this one, and has every later issue filed at once, without a card. */
  alwaysAtOnce: string
  /** On one filed at once: have each later one wait on a card again. */
  alwaysAsk: string
  /** Before what its tracker left off once filed. */
  leftOff: string
  /** Its priority, as quiet text beside them. */
  prioritised: (priority: string) => string
  showAll: string
  showLess: string
  /** Beside the buttons, while it is being filed. */
  filing: (source: string) => string
  /** Beside the buttons, while it waits its turn on the tracker. */
  waiting: (source: string) => string
  /** Beside the buttons, while it waits for the time the tracker said, as a clock says it: 14:05. */
  waitingUntil: (source: string, time: string) => string
  /** Before why it wasn't filed. */
  failed: (source: string) => string
  /** Before why it may be on the tracker already, its answer lost. */
  uncertain: (source: string) => string
  discard: string
  edit: string
  file: string
  fileAgain: string
  /** The edit form's name. */
  editing: string
  titleLabel: string
  bodyLabel: string
  labelsLabel: string
  /** Under the labels field: how to write several. */
  labelsHint: string
  /** Said when it is saved without a title. */
  titleMissing: string
  save: string
  cancel: string
  /** Once filed, around the issue's key. */
  filed: <T>(source: string, key: T) => ReadonlyArray<T | string>
  /** Read after a link that opens a new tab. */
  newTab: string
  discarded: string
}

const issueDraft: IssueDraftText = {
  kicker: (source, container) => `Issue draft · ${source} · ${container}`,
  labelled: (labels) => `Labels: ${labels.join(', ')}`,
  alwaysAtOnce: 'Always file at once',
  alwaysAsk: 'Always ask first',
  leftOff: 'Left off:',
  prioritised: (priority) => `Priority: ${priority}`,
  showAll: 'Show all',
  showLess: 'Show less',
  filing: (source) => `Filing on ${source}…`,
  waiting: (source) => `Waiting its turn on ${source}…`,
  waitingUntil: (source, time) => `${source} asked Althar to wait. Filing at ${time}…`,
  failed: (source) => `Couldn’t file it on ${source}.`,
  uncertain: (source) => `This may be on ${source} already.`,
  discard: 'Discard',
  edit: 'Edit',
  file: 'File issue',
  fileAgain: 'File again',
  editing: 'Edit the issue draft',
  titleLabel: 'Title',
  bodyLabel: 'Description',
  labelsLabel: 'Labels',
  labelsHint: 'Separate labels with commas.',
  titleMissing: 'Give it a title first',
  save: 'Save',
  cancel: 'Cancel',
  filed: (source, key) => [`Filed on ${source} as `, key],
  newTab: '(opens in a new tab)',
  discarded: 'Issue draft discarded',
}

/* ---- the offer to keep a task's parts as a preset ------------------------------------------ */

interface PresetOfferText {
  keep: string
  nearly: (preset: string) => string
  /** What the form is, for assistive technology. */
  label: string
  name: string
  /** Under the name: what keeping it does. */
  what: string
  /** Where the parts are a built-in preset but for one thing: what they are. */
  near: (preset: string, differs: string) => string
  save: string
  gotIt: string
  decline: string
  kept: (name: string) => string
  undo: string
  /** Where Keep failed and said nothing of why. */
  failed: string
  /** Behind the info mark: what parts and presets are. Each takes how its first words, the term, are drawn. */
  aboutLabel: string
  parts: <T>(term: (text: string) => T) => ReadonlyArray<T | string>
  presets: <T>(term: (text: string) => T) => ReadonlyArray<T | string>
}

const presetOffer: PresetOfferText = {
  keep: 'Keep as a preset',
  nearly: (preset) => `Nearly ${preset}`,
  label: 'Keep as a preset',
  name: 'Preset name',
  what: 'New tasks can start from these parts: where it works, who checks it, how it ends, and who leads it.',
  near: (preset, differs) => `These are ${preset}, ${differs}.`,
  save: 'Keep',
  gotIt: 'Got it',
  decline: 'Don’t offer again',
  kept: (name) => `Kept as ${name}`,
  undo: 'Undo',
  failed: 'It wasn’t kept. Try again.',
  aboutLabel: 'What are parts and presets?',
  parts: (term) => [
    term('Parts'),
    ' are how a task runs: where it works, who checks it, how it ends, and who leads it. This card shows them.',
  ],
  presets: (term) => [
    term('A preset'),
    ' is a named set of parts a new task starts from, like Change or Prototype. Changing a task’s parts later never changes its preset. Yours are in Settings › Presets.',
  ],
}

/* ---- an agent's change to a setting -------------------------------------------------------- */

interface SettingChangeText {
  kicker: string
  /** The question on a card: how many changes, and where. */
  ask: (count: number, where: string) => string
  /** Several changes, folded to a line. */
  many: (count: number) => string
  show: (count: number) => string
  hide: string
  change: string
  notNow: string
  declined: string
  undone: string
  moot: string
  /** Where: a project's settings, or Althar's own. */
  where: (section: string, project: string | null) => string
  /** Where it was made, and the person's words it acted on. */
  asAsked: (where: string, quote: string) => string
  /** The person's words, cut short. */
  cut: (quote: string) => string
  /** A change kept before it had its lines: what it was and is. */
  moved: (label: string, before: string, after: string) => string
  /** The same, where what it was or is is too long to show. */
  changed: (label: string) => string
  /** A few lines of what changed, in one. */
  joined: (lines: readonly string[]) => string
}

const settingChange: SettingChangeText = {
  kicker: 'Setting',
  ask: (count, where) => `${plural(count, { one: 'Make this change', other: `Make these ${number(count)} changes` })} in ${where}?`,
  many: (count) => plural(count, { one: '1 change', other: `${number(count)} changes` }),
  show: (count) => `Show all ${number(count)}`,
  hide: 'Hide',
  change: 'Change',
  notNow: 'Not now',
  declined: 'Not now.',
  undone: 'Undone.',
  moot: 'Nothing to do.',
  where: (section, project) => (project === null ? `Settings › ${section}` : `${project} › ${section}`),
  asAsked: (where, quote) => `${where}, as you asked: “${quote}”`,
  cut: (quote) => `${quote}…`,
  moved: (label, before, after) => `${label}: ${before} → ${after}`,
  changed: (label) => `${label} changed`,
  joined: (lines) => lines.join('; '),
}

/* ---- the coordinator asks to move a task on ------------------------------------------------ */

/** What the coordinator asks to do to a task. */
type TaskMove =
  | 'stop'
  | 'stop_turn'
  | 'hold'
  | 'restart'
  | 'done'
  | 'keep'
  | 'discard'
  | 'merge_here'
  | 'push_here'
  | 'as_is'
  | 'skip_review'
  | 'again'
  | 'hand_on'

/** A question about a task: `to` names where it goes, and `here` is what this computer is called (this Mac). */
type Question = <T>(task: T, to: string | undefined, here: string) => ReadonlyArray<T | string>

interface TaskAskText {
  kicker: string
  /** The question, with the task's title; `to` names where it goes, for a merge here (its branch) or a step handed on (the model). */
  ask: Readonly<Record<TaskMove, Question>>
  button: Readonly<Record<TaskMove, string>>
  did: Readonly<Record<TaskMove, string>>
  notNow: string
  declined: string
  /** Pressed, but the task already stood so, or the move no longer applied. */
  moot: string
  openLabel: (title: string) => string
}

const taskAsk: TaskAskText = {
  kicker: 'Task',
  ask: {
    stop: (task) => ['Stop ', task, '?'],
    stop_turn: (task) => ['Stop the lead’s turn on ', task, '?'],
    hold: (task) => ['Hold ', task, '?'],
    restart: (task) => ['Restart ', task, '?'],
    done: (task) => ['Mark ', task, ' done?'],
    keep: (task) => ['Keep ', task, ' for later?'],
    discard: (task) => ['Discard ', task, '?'],
    merge_here: (task, to, here) => ['Accept ', task, `, merging it into ${to ?? 'its default branch'} on ${here}?`],
    push_here: (task, _to, here) => ['Push what ', task, ` merged on ${here}?`],
    as_is: (task) => ['Accept ', task, ' as it is, without another review?'],
    skip_review: (task) => ['Skip the review of ', task, '?'],
    again: (task) => ['Try the stuck step of ', task, ' again?'],
    hand_on: (task, to) => ['Hand the stuck step of ', task, ` to ${to ?? 'another model'}?`],
  },
  button: {
    stop: 'Stop',
    stop_turn: 'Stop the turn',
    hold: 'Hold',
    restart: 'Restart',
    done: 'Mark done',
    keep: 'Keep for later',
    discard: 'Discard',
    merge_here: 'Accept and merge',
    push_here: 'Push',
    as_is: 'Accept it as it is',
    skip_review: 'Skip the review',
    again: 'Try again',
    hand_on: 'Hand it on',
  },
  did: {
    stop: 'Stopped.',
    stop_turn: 'Stopped the turn.',
    hold: 'Held.',
    restart: 'Restarted.',
    done: 'Marked done.',
    keep: 'Kept for later.',
    discard: 'Discarded.',
    merge_here: 'Accepted and merged.',
    push_here: 'Pushed.',
    as_is: 'Accepted as it is.',
    skip_review: 'Skipped the review.',
    again: 'Trying again.',
    hand_on: 'Handed on.',
  },
  notNow: 'Not now',
  declined: 'Not now.',
  moot: 'Nothing to do.',
  openLabel: (title) => `Open ${title}`,
}

/* ---- a task, once it runs ------------------------------------------------------------------ */

/* Its `status` is the vocabulary's, which TaskCard adds. */
interface TaskCardText {
  lead: string
  /** For a question: who answered it, where a task has a lead. */
  answeredBy: string
  open: string
  answer: string
}

const taskCard: TaskCardText = {
  lead: 'Lead',
  answeredBy: 'Answered by',
  open: 'Open task',
  answer: 'Answer',
}

interface TaskMarkText {
  task: (task: string) => string
  now: (step: string) => string
  jump: string
}

const taskMark: TaskMarkText = {
  task: (task) => `Task ${task}`,
  now: (step) => `Now: ${step}`,
  jump: 'Go to the live card',
}

/* ---- the plan, before it runs -------------------------------------------------------------- */

type LaunchPhase = 'writing' | 'sizing' | 'lead' | 'review' | 'end'

/* Its `end` and `stands` are the vocabulary's, which TaskLaunch adds. */
interface TaskLaunchText {
  task: (task: string) => string
  /** The list of presets the kicker's first word opens, to start from another. */
  presets: string
  /** Where the task came from, after the kicker: from, and the issue. */
  from: <T>(issue: T) => ReadonlyArray<T | string>
  owner: (stepIndex: number, step: { readonly agents: ReadonlyArray<unknown>; readonly label: string }, k: number) => string
  skipped: string
  /** Said to a screen reader after an effort no one set for the step, which shows dimmer. */
  byDefault: string
  skip: string
  addBack: string
  /** A control's name and what it is set to, for a screen reader: Runs on: This Mac. */
  named: (name: string, value: string) => string
  /** Why a step waits: whose runtime is out, until when. */
  waits: (name: string, until: string) => string
  endLabel: string
  /** The note of the ending your rule picks, in the menu. */
  ruleNote: (project: string, note: string) => string
  held: string
  startsIn: (seconds: number) => string
  /** Its time has come, and what keeps its clock is starting it. */
  starting: string
  startsAfterSeen: (seconds: number) => string
  /** Said once to a screen reader when the plan is first seen: that it starts on its own. */
  announce: (seconds: number) => string
  hold: string
  start: string
  startNow: string
  /** Where it works (ADR-091): the choice's name, and each place. */
  worksIn: string
  local: string
  worktree: string
  /** What each gives up, in its option's tooltip, not as a line under the choice. */
  localTip: string
  worktreeTip: string
  /** Under the choice, where it says something the switch doesn't: Local, while another task works there, what it waits for. */
  localNote: (taken: string) => string
  /** Planned in a worktree while another task works Local: why, where the coordinator didn't say. */
  localTaken: (taken: string) => string
  /** The coordinator's own reason for where it works, ended as a sentence. */
  sentence: (reason: string) => string
  /** The sentences of the line under where it works, one after another. */
  sentences: (lines: readonly string[]) => string
  /** Where it runs: the menu's name, and what a problem there offers, going back to the home. */
  runsOn: string
  useHome: (home: string) => string
  /** The branch its work goes into (ADR-093): the picker's name, the word before it after how the work ends, and a line under its list. */
  toward: string
  /** `end` is how the work ends: none (the branch pushed, no PR) and here (kept on this computer) go toward the branch. */
  into: (end: string) => string
  towardNote: string
  /** Drafting: the kicker before the preset is known, what it is at, and each row's words while it waits. */
  drafting: string
  phase: Record<LaunchPhase, string>
  /** Something still going on: Writing the brief… */
  going: (what: string) => string
  choosing: string
  open: string
  deciding: string
  /** How the work ends, while drafting hasn't come to it. */
  notYet: string
  /** Drafting, held: it won't start once planned until it is started. */
  heldDrafting: string
  /** Drafting stopped short of a plan: the kicker without a preset, what its foot says, and what it offers. */
  draft: string
  unplanned: string
  discarded: string
  plan: string
  discard: string
  /** The skip in the picker of a step that can be skipped. */
  skipStep: (step: { readonly label: string }) => string
  /** A task it waits for, as a row: its merge is the stop. */
  merges: (name: string) => string
  /** Its row's menu, by the task's name: its name, and each thing it does. */
  after: (name: string) => string
  openBlocker: (name: string) => string
  reopenBlocker: (name: string) => string
  stopWaiting: (name: string) => string
  startWithout: string
  /** The foot, while it waits, where the clock was: how many it waits for, or that one was abandoned. */
  startsWhen: (open: number) => string
  abandoned: string
  /** The foot, held while it waits: Held, and what it waits for, said after it. */
  heldBlocked: (held: string, waits: string) => string
}

/** A wait in seconds while it is short, two figures at most so the clock keeps its width; in minutes past that: 30s, 10 min. */
const shortWait = (seconds: number) => (seconds < 100 ? `${number(seconds)}s` : `${number(Math.ceil(seconds / 60))} min`)

const taskLaunch: TaskLaunchText = {
  task: (task) => `Task ${task}`,
  presets: 'Start from',
  from: (issue) => ['from ', issue],
  owner: (i, step, k) => {
    if (i === 0) return 'Lead for this task'
    if (step.agents.length > 1) return `Reviewer ${number(k + 1)} · ${step.label}`
    return step.label
  },
  skipped: 'skipped',
  byDefault: 'by default',
  skip: 'Skip',
  addBack: 'Add back',
  named: (name, value) => `${name}: ${value}`,
  waits: (name, until) => `${name} is out; waits until ${until}`,
  endLabel: 'When the work is done',
  ruleNote: (project, note) => `${project}’s rule. ${note}`,
  held: 'Held',
  startsIn: (n) => `Starts in ${shortWait(n)}`,
  starting: 'Starting…',
  startsAfterSeen: (n) => `Starts ${shortWait(n)} after you’ve seen it`,
  announce: (n) => `Starts in ${n < 100 ? `${number(n)} seconds` : `${number(Math.ceil(n / 60))} minutes`}`,
  hold: 'Hold',
  start: 'Start',
  startNow: 'Start now',
  worksIn: 'Works in',
  local: 'Local',
  worktree: 'Worktree',
  localTip: 'One task at a time; your own edits share it.',
  worktreeTip: 'Side by side with other tasks. Builds from cold.',
  localNote: (taken) => `Waits for ${taken}.`,
  localTaken: (taken) => `Local is taken by ${taken}.`,
  sentence: (reason) => reason.replace(/\.?$/, '.'),
  sentences: (lines) => lines.join(' '),
  runsOn: 'Runs on',
  useHome: (home) => `Use ${home}`,
  toward: 'Works toward',
  into: (end) => (end === 'none' || end === 'here' ? 'toward' : 'into'),
  towardNote: 'This task only. The project’s branch is beside Run.',
  drafting: 'Putting a team together',
  phase: { writing: 'Writing the brief', sizing: 'Sizing it', lead: 'Choosing a lead', review: 'Choosing a reviewer', end: 'Almost ready' },
  going: (what) => `${what}…`,
  choosing: 'Choosing…',
  open: 'Open seat',
  deciding: 'Deciding…',
  notYet: '…',
  heldDrafting: 'Held · starts when you say',
  draft: 'Draft',
  unplanned: 'No plan yet',
  discarded: 'Discarded',
  plan: 'Plan it',
  discard: 'Discard',
  skipStep: (step) => `Skip the ${step.label.toLowerCase()}`,
  merges: (name) => `${name} merges`,
  after: (name) => `After ${name}`,
  openBlocker: (name) => `Open ${name}`,
  reopenBlocker: (name) => `Reopen ${name}`,
  stopWaiting: (name) => `Stop waiting for ${name}`,
  startWithout: 'Start now, without it',
  startsWhen: (open) =>
    open === 1 ? 'Starts when it merges' : open === 2 ? 'Starts when both merge' : `Starts when all ${number(open)} merge`,
  abandoned: 'Waits for your answer',
  heldBlocked: (held, waits) => `${held} · ${waits.charAt(0).toLowerCase()}${waits.slice(1)}`,
}

/* ---- who does a task ----------------------------------------------------------------------- */

interface TeamDialogText {
  title: string
  /** A skipped step, in its picker's place: No review. */
  skipped: (label: string) => string
  /** Putting a skipped step back: Add a review. */
  add: (label: string) => string
  end: string
  cancel: string
  /** Cancel's words where nothing can be saved: there is nothing to cancel. */
  close: string
  save: string
  start: string
}

const teamDialog: TeamDialogText = {
  title: 'Team',
  skipped: (label) => `No ${label.toLowerCase()}`,
  add: (label) => `Add a ${label.toLowerCase()}`,
  end: 'When the work is done',
  cancel: 'Cancel',
  close: 'Close',
  save: 'Save',
  start: 'Start',
}

export const coordinator = {
  asideCard,
  automationCard,
  automationNote,
  automationAsk,
  issue,
  issuePart,
  issueChanges,
  issueDraft,
  presetOffer,
  settingChange,
  taskAsk,
  taskCard,
  taskMark,
  taskLaunch,
  teamDialog,
}
