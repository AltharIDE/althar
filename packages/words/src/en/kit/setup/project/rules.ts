/* A project's rules and how it works: its rules, names, instructions, plans, tracker, and what new projects start with. */

import { formats } from '../../../../formats'

const { number, plural } = formats('en-GB')

/** CharterKey: how to read a project's rules. */
interface CharterKeyText {
  /** What the key is, for a screen reader. */
  label: string
  /** An underlined word, shown underlined. */
  word: string
  wordMeans: string
  /** A command, shown as code. */
  code: string
  codeMeans: string
}

const charterKey: CharterKeyText = {
  label: 'How to read it',
  word: 'underlined',
  wordMeans: 'Built in: Althar knows what it means',
  code: 'code',
  codeMeans: 'A command, matched by how it starts',
}

/** CommandToken: a command rule as its sentence has it. */
interface CommandTokenText {
  /** Before a rule for the whole line. */
  exactly: string
  /** The × that takes it out, by the command as the rule has it. */
  remove: (command: string) => string
  /** A rule for the whole line as the rule has it, `exactly` before its command. */
  whole: (exactly: string, command: string) => string
}

const commandToken: CommandTokenText = {
  exactly: 'exactly',
  remove: (command) => `Remove ${command}`,
  whole: (exactly, command) => `${exactly} ${command}`,
}

/** NewCommandHint: under a command being added to a rule. */
interface NewCommandHintText {
  /** The choice of how it matches, for a screen reader. */
  match: string
  matches: Record<'prefix' | 'exact', string>
  /** What a rule by how it starts holds for, around the command. */
  holds: <T>(command: T) => ReadonlyArray<T | string>
  /** What a rule for the whole line holds for. */
  holdsLine: string
  /** Before anything is typed. */
  empty: Record<'prefix' | 'exact', string>
  enter: string
  adds: string
  esc: string
  leaves: string
}

const newCommandHint: NewCommandHintText = {
  match: 'How it matches',
  matches: { prefix: 'Starts with', exact: 'Exactly' },
  holds: <T>(command: T) => ['Holds for ', command],
  holdsLine: 'Holds for this line alone',
  empty: {
    prefix: 'How the command starts, * for anything',
    exact: 'The whole line, as an agent would run it',
  },
  enter: '↵',
  adds: 'adds it',
  esc: 'esc',
  leaves: 'leaves it',
}

/** CoAuthor: whether Althar signs the work it sends to the code host, shown on a commit. */
interface CoAuthorText {
  /** What it does, while it is on. */
  line: string
  /** The ask, set large, as it is turned off. */
  ask: string
  why: string
  again: string
  /** Leaves it off: the card goes, and what goes out stays. */
  leave: string
  /** The commit, for a screen reader. */
  commit: string
  /** Under the commit: who made it and when; `althar` is null while the co-author line is off. */
  committed: <T>(author: T, althar: T | null, when: string) => ReadonlyArray<T | string>
  althar: string
  /** Under the commit: what a pull request ends with while it is on, around the line it ends with. */
  opened: <T>(line: T) => ReadonlyArray<T | string>
  /** The line Althar ends a pull request with, around its linked name. */
  openedBy: <T>(althar: T) => ReadonlyArray<T | string>
  /** What goes out while it is off. */
  alone: string
}

const coAuthor: CoAuthorText = {
  line: 'On your commits and pull requests. You stay the author.',
  ask: 'Althar is free, and we have no marketing budget.',
  why: 'This line is how most developers hear about it. We’d be grateful if you left it on.',
  again: 'Put Althar back on your commits',
  leave: 'Leave it off',
  commit: 'A commit as GitHub shows it',
  committed: <T>(author: T, althar: T | null, when: string) =>
    althar === null ? [author, ' ', when] : [author, ' and ', althar, ' ', when],
  althar: 'Althar',
  opened: <T>(line: T) => ['Pull requests end with ', line],
  openedBy: <T>(althar: T) => ['Opened by ', althar, '.'],
  alone: 'Only your name goes out.',
}

/** NamingRule: how a team names its branches and pull requests. */
interface NamingRuleText {
  /** The field's name, for a screen reader: the row around it shows its own. */
  field: string
  /** What a pattern makes: `Makes feature/DEV-42-fix-login`. */
  example: (name: string) => string
  /** Where the repository's pattern comes from. */
  found: (from: string, pattern: string) => string
  /** A repository whose docs say nothing: Althar's own pattern. */
  none: (pattern: string) => string
  /** After either, as a sentence of its own, with the person's own pattern set. */
  overridden: string
  /** Either of those, with `overridden` after it. */
  withOverridden: (line: string, overridden: string) => string
  /** Takes the person's pattern back. */
  clear: string
}

const namingRule: NamingRuleText = {
  field: 'Pattern',
  example: (name) => `Makes ${name}`,
  found: (from, pattern) => `${from} says ${pattern}`,
  none: (pattern) => `Althar’s own, ${pattern}`,
  overridden: 'Yours is used instead.',
  withOverridden: (line, overridden) => `${line}. ${overridden}`,
  clear: 'Follow the repository',
}

/** TemplateSources: which template each repository's pull requests are described in. */
interface TemplateSourcesText {
  found: (path: string) => string
  none: string
}

const templateSources: TemplateSourcesText = {
  found: (path) => `${path}, filled in by the lead`,
  none: 'Althar’s own description',
}

/** Instructions: the person's own, which the coordinator and every task's lead follow. */
interface InstructionsText {
  /** The field's name. */
  field: string
  /** What goes in it, while it's empty. */
  placeholder: string
  /** How long they may be, in characters, as a number says it. */
  most: (n: string) => string
  /** Close to how long they may be: how many characters are left. */
  left: (n: number) => string
  save: string
  cancel: string
}

const instructions: InstructionsText = {
  field: 'Instructions',
  placeholder: 'How you like agents to work and talk with you: the language to write in, how to run the tests, what to ask you first.',
  most: (n) => `Up to ${n} characters`,
  left: (n) => plural(n, { one: '1 character left', other: `${number(n)} characters left` }),
  save: 'Save',
  cancel: 'Cancel',
}

interface Worded {
  readonly label: string
  readonly note: string
}

/** NewProjectDefaults: what the rules of a project start with when it is made. `thisDevice` is this Mac, this PC. */
const newProjectDefaults = (thisDevice: string) => ({
  end: {
    title: 'When a task is done',
    options: {
      draft: { label: 'Open a draft pull request', note: 'Checks run on it; you mark it ready.' },
      ready: { label: 'Open a pull request for review', note: 'Ready for review as soon as its last step passes.' },
      none: { label: 'Push the branch only', note: 'You open the pull request when you want one.' },
      here: { label: `Keep it on ${thisDevice}`, note: 'Nothing is pushed; you push it when you want.' },
    } as Record<'draft' | 'ready' | 'none' | 'here', Worded>,
  },
  pushCommits: { title: 'Push the lead’s commits automatically', note: 'If someone else pushed there, it waits for you.' },
  postScreenshots: { title: 'Post screenshots to pull requests automatically', note: '' },
  resolveConflicts: { title: 'Resolve merge conflicts automatically', note: '' },
  moveIssues: { title: 'Move issues along with their tasks', note: 'To In Progress, In Review, then Done.' },
  usageLimit: {
    title: 'When an account runs out',
    options: {
      move: { label: 'Move to the strongest model with usage left', note: 'With none left, the work waits for the reset.' },
      wait: { label: 'Wait for the reset', note: 'The work runs again at the reset.' },
      ask: { label: 'Ask me', note: 'Move it to a model with usage left, or wait for the reset.' },
    } as Record<'move' | 'wait' | 'ask', Worded>,
  },
  rotate: { title: 'Try an agent’s other accounts first', note: '' },
  /** Its choices are Settings' account strategies. */
  accountStrategy: { title: 'Account strategy' },
  afterMergeReview: {
    title: 'When a review is set after merge',
    options: {
      major: { label: 'Bring back major findings', note: 'Minor findings and nits stay in the task’s thread.' },
      all: { label: 'Bring back every finding', note: 'Any finding puts the task back in Needs you.' },
      none: { label: 'Don’t review it', note: 'A review configured before Ship is unaffected.' },
    } as Record<'major' | 'all' | 'none', Worded>,
  },
  /** Goes back to what a project starts with, named. */
  reset: (label: string) => `Use ${label}`,
})

type Countdown = 0 | 10 | 25 | 60
type RoundsOut = 'settled' | 'ask'

/** PlansAndReviews: how plans start and what review does. */
interface PlansAndReviewsText {
  countdown: { title: string; note: (seconds: Countdown) => string; label: (seconds: Countdown) => string }
  rounds: { title: string; note: string; label: (rounds: 1 | 2 | 3 | 5) => string }
  roundsOut: { title: string; note: (choice: RoundsOut) => string; label: (choice: RoundsOut) => string }
  /** Offers the default, named. */
  reset: (label: string) => string
}

const plansAndReviews: PlansAndReviewsText = {
  countdown: {
    title: 'Start a plan after',
    note: (seconds) => (seconds === 0 ? 'The plan starts as soon as it’s proposed.' : 'You can start or hold it before then.'),
    label: (seconds) =>
      seconds === 0
        ? 'Right away'
        : seconds === 60
          ? '1 minute'
          : plural(seconds, { one: '1 second', other: `${number(seconds)} seconds` }),
  },
  rounds: {
    title: 'Rounds of review',
    note: 'The last round’s fixes are not read again.',
    label: (rounds) => plural(rounds, { one: '1 round', other: `${number(rounds)} rounds` }),
  },
  roundsOut: {
    title: 'When a check finds more',
    note: (choice) =>
      choice === 'settled' ? 'The lead’s second fix is not read again. A finding left open stops the task.' : 'The task waits for you.',
    label: (choice) => (choice === 'settled' ? 'Carry on when every finding is settled' : 'Ask me'),
  },
  reset: (label) => `Default: ${label}`,
}

/** TrackerBinding: where a project's issues go. */
interface TrackerBindingText {
  title: string
  note: string
  learned: string
  container: string
  containerNote: string
  anyContainer: string
  reading: string
  gone: string
}

const trackerBinding: TrackerBindingText = {
  title: 'Issues go to',
  note: 'Where drafts are filed and issues found',
  learned: 'Where its issues are',
  container: 'Team',
  containerNote: 'Where its drafts are filed',
  anyContainer: 'As its issues say',
  reading: 'Reading its teams',
  gone: 'Disconnected. Connect it again, or choose another.',
}

/** UpstreamOffer: the one offer to push to the repository a fork forks. */
interface UpstreamOfferText {
  kicker: string
  what: (upstream: string) => string
  stays: string
  accept: string
  notNow: string
}

const upstreamOffer: UpstreamOfferText = {
  kicker: 'Push access',
  what: (upstream) => `You can push to ${upstream} now. Push new tasks’ branches there instead of your fork?`,
  stays: 'Pull requests already open stay on your fork.',
  accept: 'Push there',
  notNow: 'Not now',
}

/** RepositoryTrust: a repository's own agent settings that run something, asked of, kept, and in a task's line. */
interface RepositoryTrustText {
  kicker: string
  /** What the card asks, of a repository. */
  what: (repository: string) => string
  /** Under the files: an agent that loads them however this is answered, by its name. */
  loadsAnyway: (agents: string) => string
  trust: string
  without: string
  takeBack: string
  /** What was decided of them, as the project's settings say it. */
  trusted: string
  declined: string
  undecided: string
  changed: string
  /** The task's line's way to them. */
  review: string
  /** The dialog Review opens, of a repository. */
  reviewTitle: (repository: string) => string
  /** Under the dialog's title, which names the repository already. */
  reviewLine: string
  /** Adding a project: the step's title, of the project. */
  stepTitle: (project: string) => string
  /** The task's line once answered from it; not trusted, where an agent runs them all the same. */
  answered: { trusted: string; without: string; loadsAnyway: (agents: string) => string }
  /** What was decided of them, not trusted, where every one is an agent's that runs them all the same. */
  decidedLoadsAnyway: {
    declined: (agents: string) => string
    undecided: (agents: string) => string
    changed: (agents: string) => string
  }
  /** In the project's settings: what was decided of versions its checkout here doesn't have, of a repository. */
  elsewhere: (repository: string) => string
  /** The same, those not trusted, where others of them are: shown apart, so each has its own answer. */
  elsewhereNot: (repository: string) => string
  /** Adding a project, where what its repositories run couldn't be read. */
  unreadable: string
  tryAgain: string
  openWithout: string
}

const repositoryTrust: RepositoryTrustText = {
  kicker: 'Agent settings',
  what: (repository) => `${repository}’s agent settings run these on this computer as agents work.`,
  loadsAnyway: (agents) => `${agents} can’t be started without them yet: it runs them either way.`,
  trust: 'Trust these settings',
  without: 'Run without them',
  takeBack: 'Take back',
  trusted: 'Trusted',
  declined: 'Leads start without them',
  undecided: 'Not decided: leads start without them',
  changed: 'Changed since you trusted them: leads start without them',
  review: 'Review',
  reviewTitle: (repository) => `${repository}’s agent settings`,
  reviewLine: 'Agents run these on this computer as they work.',
  stepTitle: (project) => `Before ${project}’s agents start`,
  answered: {
    trusted: 'Trusted: its next session starts with them.',
    without: 'Its leads start without them.',
    loadsAnyway: (agents) => `Not trusted: ${agents} runs them all the same.`,
  },
  decidedLoadsAnyway: {
    declined: (agents) => `Not trusted: ${agents} runs them either way`,
    undecided: (agents) => `Not decided: ${agents} runs them either way`,
    changed: (agents) => `Changed since you trusted them: ${agents} runs them either way`,
  },
  elsewhere: (repository) => `${repository}, as a task’s branch had them`,
  elsewhereNot: (repository) => `${repository}, as a task’s branch had them, not trusted`,
  unreadable: 'Althar couldn’t read what its repositories’ agent settings run. Until it can, its leads start without them.',
  tryAgain: 'Try again',
  openWithout: 'Open the project',
}

export const rules = {
  charterKey,
  commandToken,
  newCommandHint,
  coAuthor,
  namingRule,
  templateSources,
  instructions,
  newProjectDefaults,
  plansAndReviews,
  trackerBinding,
  upstreamOffer,
  repositoryTrust,
}
