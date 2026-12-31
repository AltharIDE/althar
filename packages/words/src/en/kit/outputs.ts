/* @althar/ui/outputs: what a task made. */

import { formats } from '../../formats'

const { list, number, plural } = formats('en-GB')

/** How a change's checks went: its pushes, and those after one was sent back. */
interface Went {
  readonly pushes: number
  readonly fixes: number
}

/** One thing merging needs, as it stands: the fields of the kit's MergeNeed. */
interface Need {
  kind:
    | 'checks'
    | 'approvals'
    | 'code_owners'
    | 'changes_requested'
    | 'conversations'
    | 'up_to_date'
    | 'conflicts'
    | 'draft'
    | 'pushed'
    | 'signatures'
    | 'linear_history'
    | 'merge_queue'
    | 'other'
  state: 'met' | 'unmet' | 'waiting' | 'unknown'
  have?: number
  need?: number
  who?: readonly string[]
  said?: string
  required?: readonly string[]
  apart?: { readonly passed: number; readonly failed: readonly string[]; readonly running: number }
}

/** A stop of a Ship, and how far one goes: the values of the kit's ShipStop and ShipFar. */
type Stop = 'review' | 'push' | 'ready' | 'merge'
type Far = 'push' | 'ready' | 'merge'

/** A Ship's route: whether its review comes first, and how far it goes. */
interface Route {
  readonly review: boolean
  readonly far: Far
}

/** What a Ship's words name: the fields of the kit's ShipAbout. */
interface About {
  readonly commits: string
  readonly to: string
  readonly reviewer: string | null
  readonly theirs: boolean
}

const commits = (n: number) => plural(n, { one: '1 commit', other: `${n} commits` })

interface MergeNeedsText {
  /** The list, read out. */
  label: string
  /** Each state, read out before its line. */
  state: Record<Need['state'], string>
  /** A line's state as it is read out before what the line says. */
  stateRead: (state: string) => string
  /** What a line says, from what it is about; `host` its host's name, `target` the branch it merges into. */
  said: (need: Need, host: string, target: string) => string
  /** What to do about a crossed line, where there is something; null where there isn't. */
  todo: (need: Need, host: string) => string | null
  /** Its optional checks, apart, where any failed or still run. */
  apart: (apart: NonNullable<Need['apart']>) => string | null
  /** How its checks went, after the line that says they passed. */
  went: (went: Went) => string
  /** The met lines, folded: how many more; or, with nothing left, that the host has all it needs. */
  more: (n: number) => string
  all: (host: string) => string
  /** Its optional checks, under its required ones. */
  optional: string
}

const saidOf = (need: Need, host: string, target: string): string => {
  const { state, have = 0, need: wanted, who = [] } = need
  const unknown = (what: string) => `${what}: ${host} doesn’t say`
  switch (need.kind) {
    case 'checks': {
      const of = need.required === undefined ? 'checks' : 'required checks'
      if (state === 'unknown') return 'No checks have run yet'
      if (state === 'unmet') return who.length === 1 ? `${who[0] ?? ''} failed` : `${who.length} ${of} failed: ${list(who, 'unit')}`
      if (state === 'waiting') return wanted === undefined ? `Waiting on ${list(who)}` : `${have} of ${wanted} ${of} passed`
      if (need.required !== undefined && wanted === 0) return 'No checks required'
      return wanted === 1
        ? need.required === undefined
          ? '1 check passed'
          : 'The required check passed'
        : `${wanted ?? have} ${of} passed`
    }
    case 'approvals': {
      if (state === 'met') return who.length > 0 ? `Approved by ${list(who)}` : 'Approved'
      if (state === 'waiting') return `Waiting on a review from ${list(who)}`
      if (state === 'unknown')
        return who.length > 0 ? `Approved by ${list(who)}; how many it needs, ${host} doesn’t say` : unknown('Approvals')
      if (wanted === undefined) return 'Needs an approval'
      const left = Math.max(wanted - have, 1)
      return have === 0
        ? plural(left, { one: 'Needs an approval', other: `Needs ${left} approvals` })
        : plural(left, { one: 'Needs 1 more approval', other: `Needs ${left} more approvals` })
    }
    case 'code_owners':
      return state === 'met'
        ? 'Code owners’ review in'
        : state === 'waiting'
          ? `Waiting on a code owner: ${list(who)}`
          : state === 'unmet'
            ? 'Needs a code owner’s review'
            : unknown('Code owners’ review')
    case 'changes_requested':
      return state === 'met'
        ? 'No changes requested'
        : state === 'unknown'
          ? unknown('Changes requested')
          : who.length > 0
            ? `Changes requested by ${list(who)}`
            : 'Changes requested'
    case 'conversations': {
      if (state === 'met') return 'Conversations resolved'
      if (state === 'unknown') return unknown('Conversations resolved')
      const open = wanted === undefined ? null : wanted - have
      return open === null
        ? 'Conversations unresolved'
        : plural(open, { one: '1 conversation unresolved', other: `${open} conversations unresolved` })
    }
    case 'up_to_date':
      return state === 'met'
        ? `Up to date with ${target}`
        : state === 'unknown'
          ? have > 0
            ? `${commits(have)} behind ${target}; whether it must be up to date, ${host} doesn’t say`
            : unknown(`Up to date with ${target}`)
          : have > 0
            ? `${commits(have)} behind ${target}`
            : `Behind ${target}`
    case 'conflicts':
      return state === 'met'
        ? `No conflicts with ${target}`
        : state === 'unmet'
          ? `Conflicts with ${target}`
          : `Conflicts with ${target}: not worked out yet`
    case 'draft':
      return state === 'met' ? 'Not a draft' : 'A draft'
    case 'pushed':
      // Held for Ship, said so: Ship sends them up, not a push.
      return state === 'met'
        ? 'Nothing to push'
        : need.said !== undefined
          ? need.said
          : state === 'waiting'
            ? `${commits(have)} going up`
            : have > 0
              ? `${commits(have)} not pushed`
              : 'Its branch has parted from it'
    case 'signatures':
      return state === 'met'
        ? 'Commits signed'
        : state === 'unknown'
          ? unknown('Commits signed')
          : `${have === 0 ? 'A commit' : commits(have)} not signed`
    case 'linear_history':
      return state === 'met' ? 'Merges as a squash or rebase, for a linear history' : 'Needs a linear history: no merge commits'
    case 'merge_queue':
      return state === 'waiting' ? 'In the merge queue' : 'Merges through the merge queue'
    case 'other':
      return need.said ?? (state === 'unknown' ? unknown('Something else') : `${host} holds it back for a rule Althar can’t read`)
  }
}

const todoOf = (need: Need, host: string): string | null => {
  if (need.state !== 'unmet') return null
  switch (need.kind) {
    case 'approvals':
    case 'code_owners':
      return 'Ask for a review'
    case 'up_to_date':
      return 'Update the branch'
    case 'draft':
      return 'Mark it ready'
    case 'pushed':
      // Said as not shipped where they wait for Ship, which sends them: Ship is the card's press for them, not Push.
      return (need.have ?? 0) > 0 ? (need.said === undefined ? 'Push them' : 'Ship them') : null
    case 'linear_history':
    case 'other':
      return `See it on ${host}`
    default:
      return 'Ask the lead'
  }
}

const mergeNeeds: MergeNeedsText = {
  label: 'What merging needs',
  state: { met: 'Met', unmet: 'Missing', waiting: 'Waiting', unknown: 'Not known' },
  stateRead: (state) => `${state}: `,
  said: saidOf,
  todo: todoOf,
  apart: (apart) =>
    apart.failed.length > 0
      ? apart.failed.length === 1
        ? `optional ${apart.failed[0] ?? ''} failed`
        : `${apart.failed.length} optional failed`
      : apart.running > 0
        ? `${apart.running} optional running`
        : null,
  went: ({ pushes, fixes }) =>
    fixes === 0
      ? pushes <= 1
        ? 'on the first push'
        : 'on every push'
      : plural(fixes, { one: 'after 1 fix', other: `after ${fixes} fixes` }),
  more: (n) => plural(n, { one: '1 more met', other: `${n} more met` }),
  all: (host) => `Everything ${host} needs is met`,
  optional: 'Optional',
}

interface ChangeSetText {
  /** What the card is, read out. */
  label: string
  /** Said beside its pull request where it isn't open for accepting; with no pull request and no branch named, in its place. */
  state: Record<'draft' | 'ready' | 'merged' | 'queued' | 'branch', string>
  /** A pull request by its number, alone: PR #258. */
  pr: (n: number) => string
  /** One of several, by its repository: kestrel-api #1187. */
  named: (repo: string, n: number) => string
  onHostLabel: (repo: string, n: number, host: string) => string
  /** Work on its branch: its commits the remote doesn't have, and its files with changes no commit has, which no push takes. */
  unpushed: (n: number) => string
  uncommitted: (n: number) => string
  /** The host's page for a new pull request from the branch, pushed without a connection. */
  newPullRequest: (host: string | undefined) => string
  checksPassed: (n: number, skipped?: number) => string
  checksFailed: (names: readonly string[]) => string
  checksRunning: (passed: number, total: number) => string
  checksHeld: (name: string) => string
  /** Before any check has started, as on a pull request just opened. */
  noChecks: string
  /** How its checks went, after the line that says they passed: on the first push, on every push, after 2 fixes. */
  went: (went: Went) => string
  /** Opens the list of its checks, read out. */
  checks: string
  /** Its line whole: what it says of its checks, then how they went. */
  checksWhole: (said: string, how: string) => string
  /** Its line, read out: `Its checks`, then what it says. */
  checksLabel: (checks: string, said: string) => string
  reviewed: Record<'passed' | 'failed' | 'running', string>
  files: (n: number) => string
  diff: string
  openFile: (path: string) => string
  more: (n: number) => string
  fewer: string
}

const changeSet: ChangeSetText = {
  label: 'The change',
  state: {
    draft: 'Draft',
    ready: 'Ready to accept',
    merged: 'Merged',
    queued: 'In the merge queue',
    branch: 'On its branch',
  },
  pr: (n) => `PR #${n}`,
  named: (repo, n) => `${repo.slice(repo.lastIndexOf('/') + 1)} #${n}`,
  onHostLabel: (repo, n, host) => `Open ${repo} #${n} on ${host}`,
  unpushed: (n) => plural(n, { one: '1 commit not pushed', other: `${number(n)} commits not pushed` }),
  uncommitted: (n) => plural(n, { one: 'Uncommitted changes in 1 file', other: `Uncommitted changes in ${number(n)} files` }),
  newPullRequest: (host) => (host === undefined ? 'Open a pull request' : `Open a pull request on ${host}`),
  checksPassed: (n, skipped = 0) => {
    const ran = n - skipped
    if (skipped === 0) return plural(n, { one: '1 check passed', other: `${n} checks passed` })
    return ran === 0
      ? `${skipped} skipped`
      : plural(ran, { one: `${ran} check passed, ${skipped} skipped`, other: `${ran} checks passed, ${skipped} skipped` })
  },
  checksFailed: (names) => (names.length === 1 ? `${names[0] ?? ''} failed` : `${names.length} checks failed: ${list(names, 'unit')}`),
  checksRunning: (passed, total) => `${passed} of ${total} checks passed, the rest running`,
  checksHeld: (name) => `${name} waits on your call`,
  noChecks: 'No checks have run yet',
  went: mergeNeeds.went,
  checks: 'Its checks',
  checksWhole: (said, how) => `${said}, ${how}`,
  checksLabel: (checks, said) => `${checks}: ${said}`,
  reviewed: { passed: 'Reviewed by', failed: 'Changes asked by', running: 'Being reviewed by' },
  files: (n) => plural(n, { one: '1 file', other: `${number(n)} files` }),
  diff: 'Review the diff',
  openFile: (path) => `Open the diff of ${path}`,
  more: (n) => `${n} more folders`,
  fewer: 'Fewer folders',
}

interface ChangeTrackText extends Pick<
  ChangeSetText,
  | 'label'
  | 'noChecks'
  | 'checksWhole'
  | 'checksLabel'
  | 'checksPassed'
  | 'checksFailed'
  | 'checksRunning'
  | 'checksHeld'
  | 'went'
  | 'reviewed'
  | 'files'
  | 'diff'
  | 'openFile'
  | 'more'
  | 'fewer'
> {
  /** The track, read out. */
  order: string
  /** Said beside its pull request where it is a draft or in its branch's merge queue; the rest its line says. */
  draft: string
  queued: string
  /** A pull request by its repository and number: engine !52. */
  named: (name: string, number: string) => string
  onHostLabel: (name: string, number: string, host: string) => string
  /** Its checks, read out: whose they are. */
  checksOf: (name: string) => string
  merged: (target: string) => string
  merging: (target: string) => string
  /** Waiting on the one before it, by name. */
  after: (name: string) => string
  conflicts: (target: string) => string
  /** Its host refused it, and why, where it said. */
  refused: (why: string | undefined) => string
  /** Its branch parted from it. */
  parted: string
  /** Its files, all of them or one repository's: the choice, read out, and its first option. */
  filesOf: string
  all: string
}

const changeTrack: ChangeTrackText = {
  label: changeSet.label,
  noChecks: changeSet.noChecks,
  checksWhole: changeSet.checksWhole,
  checksLabel: changeSet.checksLabel,
  checksPassed: changeSet.checksPassed,
  checksFailed: changeSet.checksFailed,
  checksRunning: (passed, total) => `${passed} of ${total} checks passed`,
  checksHeld: changeSet.checksHeld,
  went: changeSet.went,
  reviewed: changeSet.reviewed,
  files: changeSet.files,
  diff: changeSet.diff,
  openFile: changeSet.openFile,
  more: changeSet.more,
  fewer: changeSet.fewer,
  order: 'In the order they merge',
  draft: 'Draft',
  queued: 'In the merge queue',
  named: (name, number) => `${name} ${number}`,
  onHostLabel: (name, number, host) => `Open ${name} ${number} on ${host}`,
  checksOf: (name) => `${name}’s checks`,
  merged: (target) => `Merged into ${target}`,
  merging: (target) => `Merging into ${target}`,
  after: (name) => `Merges after ${name}`,
  conflicts: (target) => `Conflicts with ${target}`,
  refused: (why) => (why === undefined || why === '' ? 'Not merged' : `Not merged: ${why}`),
  parted: 'Its branch has parted from it',
  filesOf: 'Files of',
  all: 'All',
}

interface ChangeViewText {
  title: string
  close: string
  closeKey: string
  files: (count: number) => string
  /** How much a diff since a point holds: `12 lines in 3 files`, its "since" after it. */
  measured: (lines: number, files: number) => string
  /** Files of the whole change that changed only before the point: they open it. */
  earlier: (count: number) => string
  /** Nothing changed since the point. */
  emptySince: string
  reading: string
  /** Comments made on the whole change on lines it took out, which a diff since a point numbers otherwise. */
  commentsTakenOut: string
  /** Where the change goes: `branch into main`. */
  into: (branch: string, base: string) => string
  status: Record<'added' | 'deleted' | 'renamed', string>
  movedFrom: (from: string) => string
  uncommitted: string
  uncommittedNote: string
  binary: string
  moved: (from: string) => string
  empty: string
  loading: string
  failed: string
  tryAgain: string
  truncated: string
  list: string
  /** Where generated files are listed, after the rest. */
  generatedList: string
  generated: (add: number, del: number) => string
  showGenerated: string
  /** What became of a review's findings: `3 open, 2 fixed, 1 kept`. */
  findingsSum: (open: number, fixed: number, kept: number) => string
  findingCount: (count: number) => string
  /** Where findings about no file of the change are. */
  loose: string
  untouched: string
  /** Sends the comments waiting to go, to the lead in one message. */
  send: (count: number) => string
  commentCount: (count: number) => string
  /** Comments whose lines are gone from the file. */
  commentsGone: string
  /** A markdown file's ways to show: as a page; as a page with its change marked; or as its diff. */
  show: string
  rendered: string
  renderedTip: string
  /** A drawing, a table or a notebook, as what it is. */
  shownTip: string
  changes: string
  changesTip: string
  source: string
  sourceTip: string
  /** A file's line in the list: how it changed, and that it isn't committed. */
  meta: (parts: ReadonlyArray<string>) => string
}

const changeView: ChangeViewText = {
  title: 'Changes',
  close: 'Close',
  closeKey: 'esc',
  files: (count) => plural(count, { one: '1 file', other: `${count} files` }),
  measured: (lines, files) =>
    `${plural(lines, { one: '1 line', other: `${number(lines)} lines` })} in ${plural(files, { one: '1 file', other: `${number(files)} files` })}`,
  earlier: (count) => `${number(count)} more changed earlier`,
  emptySince: 'Nothing changed since then.',
  reading: 'Reading what changed',
  commentsTakenOut: 'On lines the whole change took out.',
  into: (branch, base) => `${branch} into ${base}`,
  status: { added: 'New', deleted: 'Deleted', renamed: 'Moved' },
  movedFrom: (from) => `from ${from}`,
  uncommitted: 'Not committed',
  uncommittedNote: 'Not committed yet. Althar pushes commits only, so this part isn’t in what it pushes.',
  binary: 'A binary file. Its contents aren’t shown.',
  moved: (from) => `Moved from ${from}, with nothing else changed.`,
  empty: 'Nothing has changed yet.',
  loading: 'Reading the diff',
  failed: 'Althar couldn’t read this file’s diff.',
  tryAgain: 'Try again',
  truncated: 'Cut short here. The rest is in the file.',
  list: 'Changed files',
  generatedList: 'Generated',
  generated: (add, del) => `Made by a tool, not written: ${add} lines added, ${del} removed. Its diff is folded.`,
  showGenerated: 'Show the diff',
  findingsSum: (open, fixed, kept) =>
    list([...(open > 0 ? [`${open} open`] : []), ...(fixed > 0 ? [`${fixed} fixed`] : []), ...(kept > 0 ? [`${kept} kept`] : [])], 'unit'),
  findingCount: (count) => plural(count, { one: '1 finding', other: `${count} findings` }),
  loose: 'Not in the code',
  untouched: 'Unchanged',
  send: (count) => plural(count, { one: 'Send 1 comment', other: `Send ${count} comments` }),
  commentCount: (count) => plural(count, { one: '1 comment', other: `${count} comments` }),
  commentsGone: 'Their lines aren’t in this file’s change any more.',
  show: 'Show',
  rendered: 'Rendered',
  renderedTip: 'As a page',
  shownTip: 'As it looks',
  changes: 'Changes',
  changesTip: 'As a page, with what changed marked',
  source: 'Source',
  sourceTip: 'The diff',
  meta: (parts) => parts.join(' · '),
}

interface LineCommentsText {
  /** Where a comment is: `Lines 12–14`, `Removed line 3`. */
  lines: (side: 'new' | 'old', start: number, end: number) => string
  /** The box's name, for assistive technology: `Comment on lines 12–14`. */
  label: (lines: string) => string
  placeholder: string
  add: string
  save: string
  cancel: string
  edit: string
  remove: string
  /** Each state, as a comment's note says it. */
  draft: string
  earlier: string
  sent: string
  addressed: string
  /** Its lines aren't in the change any more. */
  gone: string
  /** A comment's place with its file, where the file isn't said above it: `src/a.ts · Line 3`. */
  inFile: (path: string, lines: string) => string
  /** The place a sent comment is on, which opens the diff there. */
  open: (path: string, lines: string) => string
  /** What a long quote leaves out. */
  more: (count: number) => string
}

const lineComments: LineCommentsText = {
  lines: (side, start, end) =>
    side === 'old'
      ? start === end
        ? `Removed line ${start}`
        : `Removed lines ${start}–${end}`
      : start === end
        ? `Line ${start}`
        : `Lines ${start}–${end}`,
  label: (lines) => `Comment on ${lines.charAt(0).toLowerCase()}${lines.slice(1)}`,
  placeholder: 'What should change here?',
  add: 'Comment',
  save: 'Save',
  cancel: 'Cancel',
  edit: 'Edit',
  remove: 'Remove',
  draft: 'Not sent',
  earlier: 'On an earlier version',
  sent: 'Sent',
  addressed: 'Addressed',
  gone: 'Its lines aren’t in the change any more.',
  inFile: (path, lines) => `${path} · ${lines}`,
  open: (path, lines) => `Open ${path}, ${lines.charAt(0).toLowerCase()}${lines.slice(1)}, in the diff`,
  more: (count) => plural(count, { one: '1 more line', other: `${count} more lines` }),
}

interface PostScreenshotsText {
  /** The line, before any are posted. */
  post: (pullRequest: string) => string
  /** The line, posted and nothing changed since. */
  posted: (pullRequest: string) => string
  /** The line, with screenshots that differ from what the pull request shows. */
  update: (pullRequest: string, changed: number | undefined) => string
  /** The line, while the project keeps it up to date itself. */
  synced: (pullRequest: string) => string
  /** The line, with some left out of this pull request. */
  withLeftOut: (line: string, leftOut: number) => string
  /** The sheet's name. */
  sheet: (pullRequest: string) => string
  /** What goes where, in its parts. `count` is the number, drawn as given. */
  goes: <T>(count: T, n: number, destination: string) => ReadonlyArray<T | string>
  /** A screenshot's toggle. */
  include: (caption: string) => string
  /** The press, before any are posted. */
  confirmPost: (n: number, pullRequest: string) => string
  /** The press, once they are. */
  confirmUpdate: (pullRequest: string) => string
  /** Pressed with every screenshot left out. */
  none: string
  /** The comment, where it can be opened. */
  open: (host: string | undefined) => string
  newTab: string
}

const postScreenshots: PostScreenshotsText = {
  post: (pr) => `Post to ${pr}`,
  posted: (pr) => `Posted to ${pr}`,
  update: (pr, changed) => (changed ? `Update ${pr} · ${changed} changed` : `Update ${pr}`),
  synced: (pr) => `Synced to ${pr}`,
  withLeftOut: (line, n) => `${line} · ${n} left out`,
  sheet: (pr) => `Screenshots on ${pr}`,
  goes: (count, n, destination) => [count, ` ${plural(n, { one: 'screenshot', other: 'screenshots' })} → ${destination}`],
  include: (caption) => `Include ${caption}`,
  confirmPost: (n, pr) => `Post ${n} to ${pr}`,
  confirmUpdate: (pr) => `Update ${pr}`,
  none: 'Choose at least one screenshot.',
  open: (host) => (host ? `Open on ${host}` : 'Open the comment'),
  newTab: '(opens in a new tab)',
}

const sentence = (parts: ReadonlyArray<string>) =>
  parts.length === 1 ? (parts[0] ?? '') : `${parts.slice(0, -1).join(', ')}, then ${parts.at(-1) ?? ''}`

interface ShipButtonText {
  ship: string
  /** Each stop's name, as the route line and the dialog have it. */
  stop: Record<Stop, string>
  /** The route line's names, small under Ship. */
  line: Record<Stop, string>
  /** The route line read out: "review, then push, then ready". */
  lineLabel: (stops: ReadonlyArray<string>) => string
  more: string
  reviewFirst: string
  reviewOn: (about: About) => string
  reviewOff: (about: About) => string
  noReviewer: string
  goesAsFarAs: string
  far: Record<Far, string>
  farNote: (far: Far, about: About) => string
  makeDefault: string
  isDefault: (route: string) => string
  insteadOf: (route: string) => string
  /** A route by name: "Review and merge". */
  routeName: (route: Route) => string
  skipReview: string
  skipReviewNote: (about: About) => string
  howItWorks: string
  /** What this Ship will do, in a sentence: the hover's words. */
  says: (route: Route, about: About, readyAlready: boolean) => string
  intro: string
  /** How to change the route in the dialog, after its intro. */
  introEdit: string
  /** What a stop does on this route, in the dialog. */
  guide: (stop: Stop, route: Route, about: About, readyAlready: boolean) => string
  /** The review's stop, in the dialog, where the task has no reviewer. */
  guideNoReviewer: (about: About) => string
  skip: (stop: string) => string
  bringBack: (stop: string) => string
  pushAlways: string
  off: string
  gotIt: string
  close: string
  /** The dialog's own Ship, named for what this route does. */
  shipAs: (route: Route, about: About) => string
  forThisShip: string
}

const shipButton: ShipButtonText = {
  ship: 'Ship',
  stop: { review: 'Review', push: 'Push', ready: 'Ready', merge: 'Merge' },
  line: { review: 'review', push: 'push', ready: 'ready', merge: 'merge' },
  lineLabel: (stops) => stops.join(', then '),
  more: 'How far it goes',
  reviewFirst: 'Review first',
  reviewOn: (about) => `${about.reviewer ?? 'Its reviewer'} reads the ${about.commits} first`,
  reviewOff: (about) => `The ${about.commits} go up as they are`,
  noReviewer: 'This task has no reviewer',
  goesAsFarAs: 'Goes as far as',
  far: { push: 'Push', ready: 'Ready', merge: 'Merged' },
  farNote: (far, about) => {
    switch (far) {
      case 'push':
        return `Pushed to ${about.to}, still a draft.`
      case 'ready':
        return about.theirs ? 'Marked ready for review: someone else merges it.' : 'Marked ready for review.'
      case 'merge':
        return 'Merged once the checks main requires pass.'
    }
  },
  makeDefault: 'Make this my default',
  isDefault: (route) => `Your default: ${route}.`,
  insteadOf: (route) => `Instead of ${route}.`,
  routeName: ({ review, far }) => {
    switch (far) {
      case 'push':
        return review ? 'Review and push' : 'Push now'
      case 'ready':
        return review ? 'Review and mark ready' : 'Push and mark ready'
      case 'merge':
        return review ? 'Review and merge' : 'Push and merge'
    }
  },
  skipReview: 'Skip the review',
  skipReviewNote: (about) => `Stops the review. The ${about.commits} go up as they are.`,
  howItWorks: 'How Ship works',
  says: ({ review, far }, about, readyAlready) =>
    `Ship ${sentence([
      ...(review ? [`reviews the ${about.commits}`] : []),
      review ? `pushes them to ${about.to}` : `pushes the ${about.commits} to ${about.to}`,
      ...(far === 'push' || readyAlready ? [] : ['marks it ready for review']),
      ...(far === 'merge' ? ['merges it once the checks main requires pass'] : []),
    ])}.`,
  intro: 'Ship takes your work toward main, one stop at a time, and stops wherever you’re needed.',
  introEdit: 'Click a stop’s icon to skip it this time.',
  guide: (stop, route, about, readyAlready) => {
    switch (stop) {
      case 'review':
        return route.review
          ? `${about.reviewer ?? 'Its reviewer'} reads your ${about.commits}. If it finds something, the lead fixes it and it reads again.`
          : 'Off for this Ship: the commits go up as they are.'
      case 'push':
        return route.review
          ? `Once the review passes, the commits go up to ${about.to}. Nothing goes up before.`
          : `The commits go up to ${about.to} straight away.`
      case 'ready':
        return readyAlready
          ? 'The pull request is ready for review already.'
          : route.far === 'push'
            ? 'Off for this Ship: the pull request stays a draft, for you to mark ready later.'
            : 'The pull request is marked ready, so people can review it and every check runs.'
      case 'merge':
        return route.far === 'merge'
          ? about.theirs
            ? 'Merged into main once someone else approves it and the checks main requires pass.'
            : 'Merged into main as soon as the checks main requires pass.'
          : about.theirs
            ? 'Off here: main needs someone else’s approval, so merging is up to them.'
            : 'Off for this Ship: merging stays yours, one press when you’re ready.'
    }
  },
  guideNoReviewer: (about) => `This task has no reviewer, so the ${about.commits} go up as they are.`,
  skip: (stop) => `Skip ${stop} this time`,
  bringBack: (stop) => `Bring ${stop} back`,
  pushAlways: 'Push always goes: it’s what Ship is for',
  off: 'Off',
  gotIt: 'Got it',
  close: 'Close',
  shipAs: ({ review, far }, about) => {
    switch (far) {
      case 'push':
        return review ? 'Review, then push' : `Push ${about.commits}`
      case 'ready':
        return review ? 'Review, then mark ready' : 'Push and mark ready'
      case 'merge':
        return review ? 'Review, then merge' : 'Push and merge'
    }
  },
  forThisShip: 'For this Ship only.',
}

const tokensWord = (n: number) =>
  n >= 1e6 ? `${(n / 1e6).toFixed(n >= 1e7 ? 0 : 1)}M` : n >= 1000 ? `${Math.round(n / 1000)}k` : String(Math.round(n))

const shareWord = (points: number) => (points >= 1 ? `${Math.round(points)}%` : points >= 0.1 ? `${points.toFixed(1)}%` : '< 0.1%')

interface UsageText {
  /** The card's name. */
  title: string
  /** A share of a week alone, for a glance: 8%. */
  share: (points: number) => string
  /** On a plan: the share of its week. */
  ofWeek: (points: number) => string
  /** Paid per use: the dollars. */
  dollars: (amount: number) => string
  /** Where nothing was read to say it. */
  unknown: string
  /** An estimated figure, said as one: ~8% of week. */
  estimate: (figure: string) => string
  /** On an estimated figure, as the pointer rests on it. */
  estimateNote: string
  /** Under the name: the models, and their tokens. */
  what: (models: ReadonlyArray<string>, tokens: number) => string
  /** Several models on one account: each with its tokens. */
  byModel: (models: ReadonlyArray<{ readonly name: string; readonly tokens: number }>) => string
}

const usage: UsageText = {
  title: 'Usage',
  share: shareWord,
  ofWeek: (points) => `${shareWord(points)} of week`,
  dollars: (amount) => (amount > 0 && amount < 0.01 ? '< $0.01' : `$${amount.toFixed(2)}`),
  unknown: '—',
  estimate: (figure) => `~${figure}`,
  estimateNote: 'An estimate',
  what: (models, tokens) => [...models, `${tokensWord(tokens)} tokens`].join(' · '),
  byModel: (models) => models.map((model) => `${model.name} ${tokensWord(model.tokens)}`).join(' · ') + ' tokens',
}

interface NoOutputsText {
  looked: (count: number) => string
}

const noOutputs: NoOutputsText = {
  looked: (count) => plural(count, { one: 'Looked at 1 file', other: `Looked at ${count} files` }),
}

/** How a check stands, as its tick says it on hover. */
const tickStates = {
  queued: 'queued',
  running: 'running',
  passed: 'passed',
  failed: 'failed',
  skipped: 'skipped',
  cancelled: 'cancelled',
  neutral: 'neutral',
}

interface ChecksWaitText {
  /** How many of its checks still run, while Ship waits at its merge stop. */
  toGo: (n: number) => string
  /** Where it can't say how many: its host doesn't say what merging requires. */
  waiting: string
  /** Its checks done already: what is left is its turn, or the merge itself. */
  next: string
  /** The ticks, as a screen reader hears the lot: as many done of as many required. */
  passed: (passed: number, total: number) => string
  /** A tick, said on hover: its check's name and how it stands. */
  tick: (name: string, state: keyof typeof tickStates) => string
  /** Takes it out of the merge, before it merges: it stops at Ready, the pull request open. */
  leave: string
}

const checksWait: ChecksWaitText = {
  toGo: (n) => plural(n, { one: '1 check to go', other: `${n} checks to go` }),
  waiting: 'Merges once checks pass',
  next: 'Merges next',
  passed: (passed, total) => `${passed} of ${total} passed`,
  tick: (name, state) => `${name}: ${tickStates[state]}`,
  leave: 'Don’t merge',
}

interface WhatItMadeText {
  /** Over what it is: a change, or what another task made. */
  story: string
  looks: string
  more: string
  less: string
  /** Under the first few of many pictures, to show them all, and back. */
  all: (count: number) => string
  fewer: string
  view: (caption: string) => string
}

/** What a task's diff is measured from (outputs/ChangeView/ChangeRange.tsx). */
interface ChangeRangeText {
  label: string
  base: string
  baseHint: string
  seen: string
  rounds: string
  /** What each is since, in the line that says how much the diff holds. */
  sinceBase: string
  sinceSeen: string
}

const changeRange: ChangeRangeText = {
  label: 'What changed since',
  base: 'Since the base',
  baseHint: 'The whole change',
  seen: 'Since you looked',
  rounds: 'Since a round',
  sinceBase: 'since the base',
  sinceSeen: 'since you looked',
}

const whatItMade: WhatItMadeText = {
  story: 'What changed',
  looks: 'What it looks like',
  more: 'Read all of it',
  less: 'Show less',
  all: (count) => `Show all ${count}`,
  fewer: 'Show fewer',
  view: (caption) => `View ${caption} full size`,
}

export const outputs = {
  mergeNeeds,
  changeSet,
  changeTrack,
  changeView,
  changeRange,
  lineComments,
  postScreenshots,
  shipButton,
  usage,
  noOutputs,
  checksWait,
  whatItMade,
}
