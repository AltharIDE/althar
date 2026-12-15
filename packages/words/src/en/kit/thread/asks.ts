/* @althar/ui/thread: what a thread asks of the person. */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** Stuck: a task that couldn't finish, asking what next. */
interface StuckText {
  kicker: string
  after: (step: string, tries: number) => string
  tried: string
  read: string
  tell: string
  tellPlaceholder: string
  send: string
  cancel: string
  empty: string
  retry: string
  /** The menu of models' name. */
  retryLabel: string
  /** The menu's last row, which opens every model. */
  all: string
  again: string
  abandon: string
  told: string
  retried: (agent: string) => string
  /** Beside what was answered, where there is something to add; none by default. */
  retriedNote?: string
  tryingAgain: string
  abandoned: string
  abandonedNote?: string
  undo: string
  report: string
}

const stuck: StuckText = {
  kicker: 'Stuck',
  after: (step, tries) => (tries === 0 ? step : `${step}, after ${plural(tries, { one: '1 try', other: `${number(tries)} tries` })}`),
  tried: 'What it tried',
  read: 'Why',
  tell: 'Tell the lead',
  tellPlaceholder: 'What should it do instead?',
  send: 'Send to the lead',
  cancel: 'Cancel',
  empty: 'Say what it should do first',
  retry: 'Continue with another model',
  retryLabel: 'Continue with',
  all: 'All models',
  again: 'Try again',
  abandon: 'Abandon this step',
  told: 'Told the lead',
  retried: (agent) => `Continuing with ${agent}`,
  tryingAgain: 'Trying again',
  abandoned: 'Abandoned',
  undo: 'Undo',
  report: 'Report this',
}

/** A permission card, its stack, and the line of what was allowed without you. */
interface PermissionText {
  kicker: string
  /** The command asked for, as the name of its block, which scrolls where it is long. */
  command: string
  position: (pos: number, total: number) => string
  legend: string
  /** Each answer, as an option, by the decision. */
  option: Record<'allow_once' | 'allow_always' | 'deny' | 'deny_always', string>
  /** Each answer, once given. */
  decided: Record<'allow_once' | 'allow_always' | 'deny' | 'deny_always', string>
  scopeLabel: string
  /** The same, for never allow. */
  neverScopeLabel: string
  prefixOption: (prefix: string) => string
  /** The same, where the prefix is set as code. */
  prefixSaid: <T>(prefix: T) => (string | T)[]
  exact: string
  inProject: (project: string) => string
  savedTo: (project: string) => string
  instead: string
  insteadPlaceholder: string
  allow: string
  deny: string
  allowAll: (n: number) => string
  keys: (n: number) => string
  undo: string
  stackDone: (allowed: number, denied: number) => string
  allowedCount: (n: number) => string
  allowedWho: (byRules: number, byLead: number, project: string) => string
  /** A request the lead allowed, in the list: the lead, and why. */
  allowedByLead: <M, W>(lead: M, why: W) => (string | M | W)[]
  /** After an answer someone else gave. */
  answeredByRule: (rule: string) => string
  /** The same, by the lead, named after. */
  answeredByLead: <T>(lead: T) => (string | T)[]
  /** The kicker of a card that can't be undone. */
  irreversible: string
  /** Its no, on the button and once said. */
  notNow: string
  notNowSaid: string
}

const permission: PermissionText = {
  kicker: 'Needs your permission',
  command: 'The command, in full',
  position: (pos, total) => `${number(pos)} of ${number(total)}`,
  legend: 'Your answer',
  option: {
    allow_once: 'Yes, this once',
    allow_always: 'Yes, and always allow',
    deny: 'No, and say what to do instead',
    deny_always: 'No, and never allow',
  },
  decided: {
    allow_once: 'Allowed once',
    allow_always: 'Allowed always',
    deny: 'Denied',
    deny_always: 'Denied always',
  },
  scopeLabel: 'What to always allow',
  neverScopeLabel: 'What to never allow',
  prefixOption: (p) => `commands starting “${p}”`,
  prefixSaid: (p) => ['commands starting ', p],
  exact: 'this exact command',
  inProject: (project) => `in ${project}`,
  savedTo: (project) => `saved to ${project} rules`,
  instead: 'What to do instead',
  insteadPlaceholder: 'Say what to do instead',
  allow: 'Allow',
  deny: 'Deny',
  allowAll: (n) => `Allow all ${number(n)}`,
  keys: (n) => `1–${number(n)} to choose`,
  undo: 'Undo',
  stackDone: (allowed, denied) => (denied > 0 ? `Allowed ${number(allowed)}, denied ${number(denied)}` : `Allowed ${number(allowed)}`),
  allowedCount: (n) => `Allowed ${number(n)} requests`,
  allowedWho: (rules, lead, project) =>
    list([...(rules > 0 ? [`${number(rules)} by ${project}’s rules`] : []), ...(lead > 0 ? [`${number(lead)} by the lead`] : [])], 'unit'),
  allowedByLead: (lead, why) => [lead, ': ', why],
  answeredByRule: (rule) => `by ${rule}`,
  answeredByLead: (lead) => ['by the lead ', lead],
  irreversible: 'Can’t be undone',
  notNow: 'Not now',
  notNowSaid: 'Not now.',
}

/** A permission's answers in small, as on a call on the home: two buttons and a menu. */
interface PermissionAnswersText {
  allowOnce: string
  deny: string
  /** The button that opens the rest, and its menu's name. */
  more: string
  /** Each "always", by what it covers: commands starting “bun test”, this exact command, its kind. */
  alwaysAllow: (scope: string) => string
  neverAllow: (scope: string) => string
  denyWithNote: string
  /** Where an "always" goes, under the menu. */
  kept: (project: string) => string
  exact: string
  prefix: (prefix: string) => string
  /** The note that says what to do instead. */
  note: { placeholder: string; submit: string }
}

const permissionAnswers: PermissionAnswersText = {
  allowOnce: 'Allow once',
  deny: 'Deny',
  more: 'More answers',
  alwaysAllow: (scope) => `Always allow ${scope}`,
  neverAllow: (scope) => `Never allow ${scope}`,
  denyWithNote: 'Deny, and say what to do instead',
  kept: (project) => `Kept in ${project}’s rules`,
  exact: permission.exact,
  prefix: permission.prefixOption,
  note: { placeholder: permission.insteadPlaceholder, submit: permission.deny },
}

/** An agent asking the person something: one to four questions in one form. */
interface QuestionText {
  /** What kind of ask it is. */
  kicker: string
  /** After the kicker, where there are several questions. */
  count: (n: number) => string
  /** Beside a question that takes several picks. */
  many: string
  /** The option that is the person's own words, and its field. */
  other: string
  otherField: string
  /** The field of a question answered in words only. */
  wordsField: string
  answer: string
  /** Said under a question left unanswered when Answer is pressed: one pick, or words. */
  missing: string
  /** The same, for a question that takes several picks. */
  missingMany: string
  /** For one with no words offered. */
  missingPick: string
  missingManyPick: string
  /** For one answered in words only. */
  missingWords: string
  /** Several things said to one question, as one phrase: A, B and C. */
  join: (said: readonly string[]) => string
  /** A question withdrawn before it was answered. */
  notAnswered: string
  /** Under what was said, where it was said elsewhere than here: on a phone the person paired, say. */
  answeredFrom: (where: string) => string
  undo: string
}

const question: QuestionText = {
  kicker: 'Needs your answer',
  count: (n) => plural(n, { one: '1 question', other: `${number(n)} questions` }),
  many: 'Pick any that apply',
  other: 'Something else',
  otherField: 'Something else, in your words',
  wordsField: 'Your answer',
  answer: 'Answer',
  missing: 'Pick one, or write your own',
  missingMany: 'Pick at least one, or write your own',
  missingPick: 'Pick one',
  missingManyPick: 'Pick at least one',
  missingWords: 'Write your answer',
  join: (said) => list(said),
  notAnswered: 'Not answered',
  answeredFrom: (where) => `Answered from ${where}`,
  undo: 'Undo',
}

/** The lead asking the person to push its new commits to the task's pull request. */
interface PushRequestText {
  /** Who asks, while it waits. */
  asks: (by: string) => string
  /** The same, when who asks isn't said. */
  asked: string
  pushed: string
  replaced: string
  closed: string
  /** Said where the branch changed since the lead asked. */
  moved: string
  /** Moved so far that nothing on the branch is new to the pull request any more. */
  nothingNew: (where: string) => string
  /** Moved so that what is on the branch can't go up: why, and what would let it. */
  blocked: Readonly<Record<'rewritten' | 'behind' | 'unknown', (where: string) => string>>
  /** Commits not listed. */
  more: (n: number) => string
  push: (n: number) => string
  pushLabel: (n: number, where: string) => string
  /** What a settled one says beneath its commits. */
  replacedNote: string
  closedNote: (where: string) => string
  openLabel: (where: string) => string
  label: (where: string) => string
}

const commits = (n: number) => plural(n, { one: '1 commit', other: `${number(n)} commits` })

const pushRequest: PushRequestText = {
  asks: (by) => `${by} asks you to push`,
  asked: 'Asks you to push',
  pushed: 'Pushed',
  replaced: 'Asked again',
  closed: 'Not pushed',
  moved: 'The branch changed since this was asked. This is what is on it now.',
  nothingNew: (where) => `Nothing on the branch is new to ${where} now.`,
  blocked: {
    rewritten: (where) =>
      `The branch changed since this was asked, and no longer has what ${where} already has, so it can’t go up without a force push. Ask the lead to put its commits back on top of ${where}’s, then to ask again.`,
    behind: (where) =>
      `${where} has commits the branch doesn’t, pushed from elsewhere, so nothing can go up until they’re in the task’s branch. Bring them in, then ask the lead again.`,
    unknown: (where) =>
      `Althar can’t tell what ${where} already has, so it can’t show what would go up. Ask the lead again, or push from a terminal.`,
  },
  more: (n) => `and ${number(n)} more`,
  push: (n) => `Push ${commits(n)}`,
  pushLabel: (n, where) => `Push ${commits(n)} to ${where}`,
  replacedNote: 'Asked again below, with more.',
  closedNote: (where) => `${where} isn’t open any more.`,
  openLabel: (where) => `Open ${where}`,
  label: (where) => `Push to ${where}`,
}

/** A step of git's a checkout is in the middle of. */
type Midway = 'merge' | 'rebase' | 'cherry-pick' | 'revert' | 'am'

/** What Althar asks before a Local task takes the person's checkout. */
interface CheckoutAskText {
  kicker: string
  who: string
  /** Its changes not committed, on what branch (null: detached). */
  changes: (repository: string, branch: string | null) => string
  /** In the middle of a step of git's, on what branch (null: detached). */
  midway: (repository: string, step: Midway, branch: string | null) => string
  /** On a branch of the person's own, which it goes back to. */
  branch: (repository: string, branch: string) => string
  /** Its untracked files, counted, which hold nothing back, with the folders most are in. */
  untracked: (untracked: { count: number; folders: readonly string[] }) => string
  wait: string
  /** Waiting for a merge or a rebase under way: nothing is to be committed. */
  waitFinished: string
  worktree: string
  switch: string
  fromBranch: (branch: string) => string
}

/** Each step of git's, as it reads in "is in the middle of …". */
const midwaySteps: Record<Midway, string> = {
  merge: 'a merge',
  rebase: 'a rebase',
  'cherry-pick': 'a cherry-pick',
  revert: 'a revert',
  am: 'a git am',
}

const checkoutAsk: CheckoutAskText = {
  kicker: 'Local',
  who: 'Before it starts',
  changes: (repository, branch) =>
    branch === null ? `${repository} has uncommitted changes.` : `${repository} has uncommitted changes on ${branch}.`,
  midway: (repository, step, branch) =>
    branch === null
      ? `${repository} is in the middle of ${midwaySteps[step]}.`
      : `${repository} is in the middle of ${midwaySteps[step]} on ${branch}.`,
  branch: (repository, branch) => `${repository} is on ${branch}, and goes back to it when you settle this task.`,
  untracked: ({ count, folders }) =>
    plural(count, {
      one: '1 untracked file stays as it is.',
      other:
        folders.length === 0
          ? `${number(count)} untracked files stay as they are.`
          : `${number(count)} untracked files, mostly in ${list(folders.map((name) => `${name}/`))}, stay as they are.`,
    }),
  wait: 'Wait until they’re committed',
  waitFinished: 'Wait until it’s finished',
  worktree: 'Start in a worktree',
  switch: 'Check out its branch',
  fromBranch: (branch) => `Start from ${branch}`,
}

/** An account out of usage: the work it paused, and where to move it. */
interface RateLimitText {
  kicker: string
  /** Whose limit, and until when; null where it didn't say. */
  what: (runtime: string, resets: string | null) => string
  /** What it paused, around the list of paused work. */
  paused: <T>(items: T) => (string | T)[]
  /** Between items of that list: before item i of n. */
  separator: (i: number, n: number) => string
  /** Every model it could move to is out too. */
  noneFree: string
  /** The button, around the model it moves to. */
  continueWith: <T>(model: T) => (string | T)[]
  choose: string
  /** The menu's heading, for one piece of work paused or several. */
  menu: (several: boolean) => string
  /** Under the menu's heading, where there is something to say: that several move together. */
  note: (several: boolean) => string | undefined
  wait: (resets: string) => string
  again: (runtime: string) => string
  moved: (model: string) => string
  /** Beside what was answered, where there is something to add; none by default. */
  movedNote?: string
  waiting: (resets: string) => string
  waitingNote?: string
  /** On work that waits on its own, kept waiting: opens the card again, to move it on after all. */
  reopen: string
  tryingAgain: (runtime: string) => string
  /** Go on without the step: for a review. */
  skip: string
  skipped: string
  skippedNote?: string
}

const rateLimit: RateLimitText = {
  kicker: 'Out of usage',
  what: (runtime, resets) =>
    resets === null ? `${runtime} reached its usage limit.` : `${runtime} reached its usage limit, until ${resets}.`,
  paused: (items) => ['Paused ', items, '.'],
  separator: (i, n) => (i === n - 1 ? ' and ' : ', '),
  noneFree: 'No other model is free now.',
  continueWith: (model) => ['Continue with ', model],
  choose: 'Choose another model',
  menu: (several) => (several ? 'Move the paused work to' : 'Continue the step with'),
  note: (several) => (several ? 'Moves the lead and every paused step' : undefined),
  wait: (resets) => `Wait until ${resets}`,
  again: (runtime) => `Try ${runtime} again`,
  moved: (model) => `Moved to ${model}`,
  waiting: (resets) => `Waiting until ${resets}`,
  reopen: 'Pick another model',
  tryingAgain: (runtime) => `Trying ${runtime} again`,
  skip: 'Skip the review',
  skipped: 'Skipped the review',
}

/** A task's use of this computer: the ask, and the card while it uses it. */
interface ComputerUseText {
  /** What the region is called. */
  label: string
  /** The card's name. */
  name: string
  kicker: string
  /** What a yes lets it do, with the screen where it may be shared. */
  scope: (display: boolean) => string
  /** The keys that stop it from anywhere, where it has them, before what they do. */
  stopsIt: <T>(keys: T) => (string | T)[]
  allow: string
  notNow: string
  allowed: string
  declined: string
  /** The display, as a picture of it is named. */
  primaryDisplay: string
  takeOver: string
  resume: string
  stop: string
  /** The last picture it took, of a window by its app or of the display. */
  latest: (of: string) => string
  view: (of: string) => string
}

const computerUse: ComputerUseText = {
  label: 'Computer use',
  name: 'Computer use',
  kicker: 'Asks to use this computer',
  scope: (display) =>
    display
      ? 'It can use any app or window, type and click, and see your screen, until this turn ends.'
      : 'It can use any app or window, and type and click in them, until this turn ends.',
  stopsIt: (keys) => [keys, 'stops it'],
  allow: 'Allow for this turn',
  notNow: 'Not now',
  allowed: 'Allowed for this turn',
  declined: 'Not now',
  primaryDisplay: 'the primary display',
  takeOver: 'Take over',
  resume: 'Resume',
  stop: 'Stop',
  latest: (of) => `Latest view of ${of}`,
  view: (of) => `View the latest view of ${of} full size`,
}

export const asks = { stuck, permission, permissionAnswers, question, pushRequest, checkoutAsk, rateLimit, computerUse }
