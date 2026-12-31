import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** A day ahead: tonight, today and tomorrow, then the day of the week, then the date, each as the system writes it. */
type DayAhead =
  | { readonly kind: 'tonight' | 'today' | 'tomorrow' }
  | { readonly kind: 'weekday'; readonly day: string }
  | { readonly kind: 'date'; readonly date: string }

/** A day ahead, read in a sentence: "Runs next Friday" would read as a week later; "on" keeps it this one. */
const dayAhead = (when: DayAhead) => {
  switch (when.kind) {
    case 'tonight':
      return 'tonight'
    case 'today':
      return 'today'
    case 'tomorrow':
      return 'tomorrow'
    case 'weekday':
      return `on ${when.day}`
    case 'date':
      return `on ${when.date}`
  }
}

/** What every part says about an automation, the same wherever it shows. */
const automationWords = {
  /* Where it stands. */
  proposed: 'Off until you turn it on',
  pausedItself: 'Paused itself',
  paused: 'Paused',
  allPaused: 'All paused',
  on: 'On',
  /** On, and running as something happens: at a card's right, and under its name on its page. */
  watching: 'Watching',
  runningSince: (when: string) => `Running since ${when}`,
  /** When it runs next, read in a sentence: tomorrow at 9:00, tonight at 2:00, on Friday at 16:00. */
  nextAt: (when: DayAhead, time: string) => `${dayAhead(when)} at ${time}`,
  /** When it runs next, as a card says it at its right: Next tomorrow 9:00. */
  next: (when: DayAhead, time: string) => `Next ${dayAhead(when)} ${time}`,
  /** When it runs next, under its name on its page. */
  runsNext: (when: DayAhead, time: string) => `Runs next ${dayAhead(when)} at ${time}`,
  /* When a run was. */
  ranToday: (time: string) => `Today ${time}`,
  ranYesterday: (time: string) => `Yesterday ${time}`,
  /** On a day of the last week, or an earlier date. */
  ranOn: (day: string, time: string) => `${day} ${time}`,
  /* What came of a run. */
  made: 'Made something',
  nothing: 'Nothing to do',
  failed: 'Failed',
  missed: (computer: string) => `Missed while ${computer} slept`,
  skipped: 'Skipped',
  running: 'Running',
  starting: 'Starting',
  needsYou: 'Needs you',
  needsYouOn: (what: string) => `Needs you · ${what}`,
  runningOn: (what: string) => `Running · ${what}`,
  /* What each run ends in. */
  endNone: (computer: string) => `Nothing leaves ${computer}`,
  endDraft: 'Open a draft pull request',
  endReady: 'Open a pull request, ready for review',
  endReview: 'Review each new pull request',
  /** On something that happens to a pull request: a review of that one. */
  endReviewIt: 'Review the pull request',
  /* Its limits. */
  allowEverything: 'Allow everything',
  allowEverythingNote: 'Never pushes to the default branch or merges.',
  allowEverythingOn: 'On. Never pushes to the default branch or merges.',
  allowEverythingOff: 'Off: the project’s rules hold.',
  postsReviews: 'Post its reviews without asking',
  reviewScope: 'Pull requests to review',
  reviewEvery: 'Every pull request',
  reviewRequested: 'Only those that ask for my review',
  newPushes: 'Review new pushes',
  newPushesOn: 'On',
  newPushesOff: 'Off',
  postsReviewsNote: 'Pull requests from outside the team still wait for you.',
  stopsAfter: 'Stops after',
  asleep: (computer: string) => `If ${computer} is asleep`,
  asleepNote: 'Or Althar is closed',
  lateOnce: 'Run once when it’s back, if it’s not too late',
  lateSkip: 'Skip it, and wait for the next time',
  places: 'Agent places',
  placesWords: 'One, after your own work',
  fails: 'If it fails',
  failsWords: 'Pauses after three in a row',
  pullRequests: 'Open pull requests',
  pullRequestsWords: 'Five at most',
  minutes: (n: number) => {
    if (n % 60 === 0) return plural(n / 60, { one: '1 hour', other: `${number(n / 60)} hours` })
    return n === 90 ? '1½ hours' : plural(n, { other: `${number(n)} minutes` })
  },
  /* A schedule of a kind a newer Althar has, and why nothing of its automation changes here. */
  unknownSchedule: 'A newer kind of schedule',
  unknownScheduleNote: 'Update this Althar to change it.',
  /** What starts it, picked first: a time, or what something happens to. Read on with one of `presets` or `events`. */
  starts: { time: 'On a schedule', pullRequest: 'A pull request', branch: 'The default branch', issue: 'An issue' },
  /** What happens to it, by its kind (`AutomationEvent`), read after what it happens to: A pull request · opens. */
  events: {
    pullRequestOpened: 'opens',
    reviewRequested: 'asks for my review',
    pullRequestPushed: 'gets new commits',
    checksFailed: 'has failing checks',
    pullRequestConflicted: 'has conflicts',
    pullRequestApproved: 'is approved',
    changesRequested: 'has changes requested',
    pullRequestCommented: 'gets a comment',
    mentioned: 'mentions me',
    pullRequestMerged: 'merges',
    pullRequestClosed: 'closes unmerged',
    branchPushed: 'gets new commits',
    branchChecksFailed: 'has failing checks',
    issueOpened: 'opens',
    issueAssigned: 'is assigned to me',
    /** Its label follows. */
    issueLabeled: 'gets a label',
  },
  /** What a filter reads, by its field (`FilterField`). */
  fields: {
    title: 'Title',
    author: 'Author',
    source: 'Branch',
    target: 'Target branch',
    check: 'Failed check',
    comment: 'Comment',
    commenter: 'Commenter',
    label: 'Label',
  },
  /** How it compares, by its match (`FilterMatch`), read between the two: Title · contains · fix. */
  matches: { contains: 'contains', excludes: 'doesn’t contain', is: 'is', isNot: 'isn’t', matches: 'matches regex' },
  /** In place of a pattern not written yet: one as an example. */
  pattern: '^(fix|feat)',
  /** A pattern that doesn't read as one. */
  badPattern: 'This isn’t a valid regex',
  /** The times it offers. */
  presets: {
    weekdays: 'Every weekday at 9:00',
    daily: 'Every day at 9:00',
    monday: 'Every Monday at 9:00',
    friday: 'Every Friday at 16:00',
    nightly: 'Every night at 2:00',
    hourly: 'Every hour',
  },
  /** New automations filled in, for the person to change or keep: each prompt is theirs once taken. */
  starters: {
    dependencies: {
      name: 'Nightly dependency check',
      prompt:
        'Check the dependencies for new releases and security advisories. Where an update is safe, make it and run the tests; if they pass, open a draft pull request, and say what you left and why.',
    },
    reviews: {
      name: 'Review pull requests that ask for my review',
      prompt:
        'Review each new pull request: what it changes, what could break, and what it leaves out, such as tests or docs. Keep to what matters.',
    },
    checks: {
      name: 'Fix failing checks',
      prompt:
        'Find why the checks failed at the default branch’s latest commit. If it’s in the code, fix it and open a draft pull request; if it’s flaky or outside the code, say so.',
    },
    bugs: {
      name: 'Look into new bugs',
      /** The label it runs on, as trackers usually name it. */
      label: 'bug',
      prompt:
        'Reproduce the bug the issue reports and find where it comes from. If the fix is small and clear, make it with a test and open a draft pull request; otherwise, say what you found.',
    },
    issues: {
      name: 'Triage new issues',
      prompt:
        'Read the issues opened since the last run. For each, say what it is about, how big it looks and where in the code it lands, and flag any that need me today.',
    },
  },
}

/** A project's Automations room. */
const automationsView = {
  reading: 'Reading the automations',
  readingOne: 'Reading the automation',
  where: 'Only while Althar is open.',
  /** Paused itself, where the runtime didn't say why. */
  why: 'Its last runs failed.',
  /** Where the workspace doesn't show them: what isn't shown, and what still holds there. */
  unshownTitle: (home: string) => `This project’s automations stay on ${home} for now`,
  unshownLine: (far: string) => `${far} They still run there on their schedules.`,
}

/** An automation's card in a conversation. */
const automationInThread = {
  failed: (why: string) => `That didn’t go through. ${why}`,
}

const automationCard = {
  /** There was no reviewer before the change. */
  noReviewer: 'None',
  /** Who does a run's work and how hard it thinks, where a change moved that: Claude Opus 5, high effort. */
  atEffort: (model: string, effort: string) => `${model}, ${effort.toLowerCase()} effort`,
  /** At none set for it, so at the model's own. */
  ownEffort: (model: string) => `${model}, its default effort`,
}

export const automations = { automationWords, automationsView, automationInThread, automationCard }
