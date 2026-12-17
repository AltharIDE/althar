/* @althar/ui/thread: reviews, changes, checks and runs, and what reached outside the repository. */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** A review step: its verdict, its tally and its findings. */
interface ReviewText {
  label: string
  round: (n: number) => string
  severity: Record<'high' | 'medium' | 'low', string>
  verdict: Record<'pass' | 'changes' | 'blocked', string>
  reviewing: (n: number) => string
  combine: string
  tally: {
    yours: (n: number) => string
    toLead: (n: number) => string
    all: (n: number) => string
    open: (open: number, of: number) => string
    /** Once every finding is settled: how many were fixed and how many set aside, either may be none. */
    settled: (fixed: number, aside: number) => string
  }
  /** The tally, once the lead settled every finding. */
  byLead: (said: string) => string
  detail: string
  needsCall: string
  /** A reviewer that disagrees with a finding, and why. */
  disagrees: <M, T>(model: M, said: T) => (string | M | T)[]
  haveFixed: string
  sayWhat: string
  dismiss: string
  undo: string
  reopen: string
  addReason: string
  leftToLead: string
  /** Fixed by the lead, in a round when the consumer says which. */
  fixedIn: (round?: number) => string
  askedFix: string
  toldLead: string
  setAside: string
  dismissed: string
  tellPlaceholder: string
  reasonPlaceholder: string
  send: string
  save: string
  cancel: string
  skip: string
  emptyTell: string
  emptyReason: string
  leaveRest: (all: boolean) => string
  instructions: (name: string) => string
}

const review: ReviewText = {
  label: 'Review',
  round: (n) => `round ${number(n)}`,
  severity: { high: 'High', medium: 'Medium', low: 'Low' },
  verdict: { pass: 'Passed', changes: 'Changes requested', blocked: 'Blocked' },
  reviewing: (n) => `${number(n)} reviewers, then combined`,
  combine: 'Combine',
  tally: {
    yours: (n) => `${number(n)} for you`,
    toLead: (n) => `${number(n)} back to the lead`,
    all: (n) => `${number(n)} findings`,
    open: (open, of) => `${number(open)} of ${number(of)} open`,
    settled: (fixed, aside) =>
      list([...(fixed > 0 ? [`${number(fixed)} fixed`] : []), ...(aside > 0 ? [`${number(aside)} set aside`] : [])], 'unit'),
  },
  byLead: (said) => `${said} by the lead`,
  detail: 'Findings',
  needsCall: 'Needs your call',
  disagrees: (model, said) => [model, ' disagrees: ', said],
  haveFixed: 'Have it fixed',
  sayWhat: 'Say what to do',
  dismiss: 'Dismiss',
  undo: 'Undo',
  reopen: 'Reopen',
  addReason: 'Add a reason',
  leftToLead: 'Left to the lead',
  fixedIn: (round) => (round ? `Fixed by the lead in round ${number(round)}` : 'Fixed by the lead'),
  askedFix: 'You asked the lead to fix it',
  toldLead: 'You told the lead',
  setAside: 'Set aside by the lead',
  dismissed: 'Dismissed by you',
  tellPlaceholder: 'What the lead should do instead',
  reasonPlaceholder: 'Why it doesn’t apply',
  send: 'Send to the lead',
  save: 'Save',
  cancel: 'Cancel',
  skip: 'Skip',
  emptyTell: 'Say what the lead should do',
  emptyReason: 'Write a reason, or skip',
  leaveRest: (all) => (all ? 'Leave them to the lead' : 'Leave the rest to the lead'),
  instructions: (name) => `Reviewed with your instructions · ${name}`,
}

/** The project's setting for how review findings reach you; its choices are the foundations' own. */
const findingsReachMenu = {
  label: 'Findings reach you',
  menu: 'Review findings reach you',
  note: (project: string) => `For every review in ${project}`,
}

/** A review drafted of someone else's pull request, as a card. */
interface ReviewDraftText {
  /** What it is and what it reviews: Review draft · GitHub · kestrel/api #1212. */
  kicker: (source: string, repository: string, number: string) => string
  /** Who opened it, why it counts as from outside, and who drafted the review. */
  meta: (author: string, outside: string | null, drafter: string | null) => string
  /** Why it counts as from outside. */
  outside: Readonly<Record<'fork' | 'author', string>>
  /** The verdict's name, beside its choice. */
  verdict: string
  verdicts: Readonly<Record<'comment' | 'approve' | 'changes', string>>
  /** The lead's verdict, beside the choice: only a suggestion. */
  suggests: (drafter: string | null, verdict: string) => string
  /** Said beside the verdict when it is posted with none chosen. */
  verdictMissing: string
  /** The verdict, where it can't be chosen here and none is. */
  noVerdict: string
  /** The list of comments, for assistive technology. */
  comments: string
  kept: string
  dropped: string
  /** A comment's switch: where it is. */
  keep: (where: string) => string
  /** Beside the buttons, until it is posted. */
  note: (source: string, as: string | null, kept: number, total: number) => string
  /** Beside the buttons, while it is posted. */
  posting: (source: string) => string
  /** Before why it wasn't posted. */
  failed: (source: string) => string
  /** Before why it may be on the host already, its answer lost. */
  uncertain: (source: string) => string
  /** Under a card from outside: whose words it was written from. */
  steered: (author: string) => string
  /** What the lead could reach, where the consumer can say. */
  reach: string
  discard: string
  edit: string
  post: string
  /** For an automation's review: post this one, and its next ones without asking. */
  postFromNow: string
  postAgain: string
  /** The edit form's name. */
  editing: string
  summaryLabel: string
  commentLabel: (where: string) => string
  /** Said when it is saved without a summary, or a comment without words. */
  summaryMissing: string
  commentMissing: string
  save: string
  cancel: string
  /** Once posted: on what, with which verdict (set strong), and how many comments. */
  posted: <T>(pullRequest: string, verdict: T, comments: number) => (string | T)[]
  open: (source: string) => string
  /** Read after a link that opens a new tab. */
  newTab: string
  discarded: string
}

const reviewDraft: ReviewDraftText = {
  kicker: (source, repository, pullRequest) => `Review draft · ${source} · ${repository} ${pullRequest}`,
  meta: (author, outside, drafter) =>
    [outside === null ? author : `${author}, ${outside}`, ...(drafter === null ? [] : [`drafted by ${drafter}`])].join(' · '),
  outside: { fork: 'from a fork', author: 'from outside the team' },
  verdict: 'Your verdict',
  verdicts: { comment: 'Comment', approve: 'Approve', changes: 'Request changes' },
  suggests: (drafter, verdict) => `${drafter ?? 'The lead'} suggests ${verdict}`,
  verdictMissing: 'Choose a verdict first',
  noVerdict: 'None chosen',
  comments: 'Comments on the code',
  kept: 'Kept',
  dropped: 'Dropped',
  keep: (where) => `Keep the comment on ${where}`,
  note: (_source, as, kept, total) => {
    const posts = [...(as === null ? [] : [`as ${as}`]), ...(total === 0 ? [] : [`${number(kept)} of ${number(total)} comments`])]
    return posts.length === 0 ? '' : `Posts ${list(posts, 'unit')}`
  },
  posting: (source) => `Posting on ${source}…`,
  failed: (source) => `Couldn’t post it on ${source}.`,
  uncertain: (source) => `This may be on ${source} already.`,
  steered: (author) => `Written from ${author}’s code and words, which may try to steer it.`,
  reach: 'What it could reach',
  discard: 'Discard',
  edit: 'Edit',
  post: 'Post review',
  postFromNow: 'Post this automation’s reviews from now on',
  postAgain: 'Post again',
  editing: 'Edit the review draft',
  summaryLabel: 'Summary',
  commentLabel: (where) => `Comment on ${where}`,
  summaryMissing: 'Write a summary first',
  commentMissing: 'Write the comment, or drop it',
  save: 'Save',
  cancel: 'Cancel',
  posted: (pullRequest, verdict, comments) => [
    `Review posted on ${pullRequest}: `,
    verdict,
    `, ${plural(comments, { one: '1 comment', other: `${number(comments)} comments` })}`,
  ],
  open: (source) => `Open on ${source}`,
  newTab: '(opens in a new tab)',
  discarded: 'Review draft discarded',
}

/** A reviewer's verdict and findings, in a task's thread. */
interface ReviewerText {
  pass: string
  passWith: (count: number) => string
  changes: (count: number) => string
  weight: Record<'blocking' | 'major' | 'minor' | 'nit', string>
}

const reviewer: ReviewerText = {
  pass: 'Looks good to me.',
  passWith: (count) => plural(count, { one: 'Looks good, with one note:', other: `Looks good, with ${number(count)} notes:` }),
  changes: (count) =>
    count === 0
      ? 'Needs changes.'
      : plural(count, { one: 'Needs changes: one finding.', other: `Needs changes: ${number(count)} findings.` }),
  weight: { blocking: 'Blocking', major: 'Major', minor: 'Minor', nit: 'Nit' },
}

/** A review's finding, as a note in the code. */
interface FindingNoteText {
  weight: Record<'blocking' | 'major' | 'minor' | 'nit', string>
  fixed: string
  kept: string
  more: string
  less: string
}

const findingNote: FindingNoteText = {
  weight: { blocking: 'Blocking', major: 'Major', minor: 'Minor', nit: 'Nit' },
  fixed: 'Fixed',
  kept: 'Kept',
  more: 'More',
  less: 'Less',
}

/** A review offered to a task that has none. */
interface ReviewOfferText {
  ask: string
  /** Putting the reviewer named on: Add GPT-6.1 Sol. */
  add: (who: string) => string
  decline: string
  /** Once added: who reviews it. */
  added: (who: string) => string
  /** Once turned down, or no longer the task's to take. */
  declined: string
}

const reviewOffer: ReviewOfferText = {
  ask: 'Add a review?',
  add: (who) => `Add ${who}`,
  decline: 'No thanks',
  added: (who) => `${who} reviews it.`,
  declined: 'No review.',
}

/** A round of review, in one line of the thread. */
interface ReviewLineText {
  review: string
  passed: string
  notes: (count: number) => string
  findings: (count: number) => string
  changes: string
}

const reviewLine: ReviewLineText = {
  review: 'Review',
  passed: 'Passed',
  notes: (count) => plural(count, { one: '1 note', other: `${number(count)} notes` }),
  findings: (count) => plural(count, { one: '1 finding', other: `${number(count)} findings` }),
  changes: 'Needs changes',
}

/** A small change's card: its route as stops, and what waits on the person. */
interface SmallChangeText {
  kicker: string
  fullTask: string
  change: string
  checks: string
  merge: string
  review: string
  started: (at: string) => string
  checksRunning: (passed: number, total: number) => string
  checksPassed: string
  checksFailed: (name: string | null) => string
  checksNone: string
  ready: string
  merging: string
  queued: string
  afterMerge: string
  beforeMerge: string
  reviewing: string
  clear: string
  quiet: string
  found: (count: number) => string
  fixing: string
  left: (count: number) => string
  stopped: string
  addReview: string
  changeTeam: string
  seeFindings: string
  choices: string
  before: string
  beforeNote: string
  after: string
  none: string
}

const smallChange: SmallChangeText = {
  kicker: 'Small change',
  fullTask: 'Full task',
  change: 'Change',
  checks: 'Checks',
  merge: 'Merge',
  review: 'Review',
  started: (at) => `Started ${at}`,
  checksRunning: (passed, total) => `${number(passed)} of ${number(total)}`,
  checksPassed: 'Passed',
  checksFailed: (name) => (name === null ? 'Failed' : `${name} failed`),
  checksNone: 'None',
  ready: 'Ready',
  merging: 'Merging',
  queued: 'In the queue',
  afterMerge: 'After merge',
  beforeMerge: 'Before merge',
  reviewing: 'Reading',
  clear: 'Nothing found',
  quiet: 'Nothing major',
  found: (count) => `${number(count)} found`,
  fixing: 'Being fixed',
  left: (count) => `${number(count)} left as is`,
  stopped: 'Stopped',
  addReview: 'Review',
  changeTeam: 'Change the team…',
  seeFindings: 'See findings',
  choices: 'Review',
  before: 'Before it merges',
  beforeNote: 'Makes it a full task',
  after: 'After it merges',
  none: 'No review',
}

/** A task's finished view: what it built, and its proof. */
interface EvidenceText {
  /** What the task built, above its proof. */
  built: string
  title: string
  /** What couldn't be shown, as its own list. */
  unverified: string
  kinds: Record<'screenshot' | 'recording' | 'command' | 'test_run' | 'response' | 'log' | 'note', string>
  exit: (code: number) => string
  /** The button that opens what a command printed; aria-expanded says whether it is open. */
  open: (caption: string) => string
  /** The pictures' own words. */
  shots: { label: string }
}

const evidence: EvidenceText = {
  built: 'What it built',
  title: 'Evidence',
  unverified: 'Unverified',
  kinds: {
    screenshot: 'Screenshot',
    recording: 'Recording',
    command: 'Command',
    test_run: 'Test run',
    response: 'Response',
    log: 'Log',
    note: 'Note',
  },
  exit: (code) => `exit ${code}`,
  open: (caption) => `What it printed: ${caption}`,
  shots: { label: 'Screenshots' },
}

/** What a lead checked other than by looking, under its result. */
interface CheckedText {
  checked: string
  notChecked: string
  /** A check's row, read out: what it printed, by its caption. */
  printed: (caption: string) => string
}

const checked: CheckedText = {
  checked: 'What it checked',
  notChecked: 'Not checked',
  printed: (caption) => `What it printed: ${caption}`,
}

/** The merge line of a branch: each pull request and where it stands. */
interface MergeLineText {
  /** What the card is, for a screen reader, unless the consumer says. */
  label: string
  state: Record<'waiting' | 'checks' | 'queued' | 'merging' | 'merged' | 'sent_back' | 'conflict', string>
  /** The folded line, around the pull requests' numbers. */
  merged: <T>(pulls: T) => (string | T)[]
  /** Between those numbers. */
  separator: string
  /** Around the branch, where it isn't the default. */
  into: <T>(branch: T) => (string | T)[]
  /** Read after a link that opens a new tab. */
  newTab: string
}

const mergeLine: MergeLineText = {
  label: 'Merge line',
  state: {
    waiting: 'Waiting',
    checks: 'Checks running',
    queued: 'In the queue',
    merging: 'Merging',
    merged: 'Merged',
    sent_back: 'Sent back',
    conflict: 'Conflict',
  },
  merged: (pulls) => ['Merged ', pulls],
  separator: ', ',
  into: (branch) => ['Into ', branch],
  newTab: '(opens in a new tab)',
}

/** What was picked from other tools and didn't come in. */
interface NotBroughtInText {
  tryAgain: string
  trying: string
  tried: string
  /** The name of one that didn't come in, where why follows it. */
  named: (name: string) => string
}

const notBroughtIn: NotBroughtInText = {
  tryAgain: 'Try again',
  trying: 'Trying again…',
  tried: 'Tried again.',
  named: (name) => `${name}:`,
}

/** A run of the project Althar started, and its console. */
interface RunCardText {
  starting: string
  failed: string
  finished: string
  stopped: string
  stop: string
  stopLabel: (called: string) => string
  again: string
  againLabel: (called: string) => string
  help: string
  helpLabel: (called: string) => string
  openLabel: (url: string) => string
  output: string
  outputOf: (called: string) => string
  copy: string
  label: (where: string) => string
}

const runCard: RunCardText = {
  starting: 'Starting',
  failed: 'Failed',
  finished: 'Finished',
  stopped: 'Stopped',
  stop: 'Stop',
  stopLabel: (called) => `Stop ${called}`,
  again: 'Run again',
  againLabel: (called) => `Run ${called} again`,
  help: 'Help me fix it',
  helpLabel: (called) => `Help me fix ${called}`,
  openLabel: (url) => `Open ${url}`,
  output: 'Output',
  outputOf: (called) => `Output of ${called}`,
  copy: 'Copy command',
  label: (where) => `Run of ${where}`,
}

/** What was read, searched or called outside the repository. */
interface ExternalText {
  read: string
  searched: string
  pages: (n: number) => string
  results: (n: number) => string
  /** The first hosts, named beside several pages. */
  hosts: (names: readonly string[]) => string
  /** Hosts beyond the first two. */
  more: (n: number) => string
  /** Read after a link that opens a new tab. */
  newTab: string
}

const external: ExternalText = {
  read: 'Read',
  searched: 'Searched',
  pages: (n) => `${number(n)} web pages`,
  results: (n) => `${number(n)} results`,
  hosts: (names) => list(names, 'unit'),
  more: (n) => `+${number(n)}`,
  newTab: '(opens in a new tab)',
}

/** A call to an MCP server that acted on the outside world, as a card. */
const mcpAct = {
  /** The link to see what it did. */
  open: 'Open',
}

export const reviews = {
  review,
  findingsReachMenu,
  reviewDraft,
  reviewer,
  findingNote,
  reviewOffer,
  reviewLine,
  smallChange,
  evidence,
  checked,
  mergeLine,
  notBroughtIn,
  runCard,
  external,
  mcpAct,
}
