/* A task’s outputs: what it made, its pull requests and Ship (features/task/Outputs.tsx, Failure.tsx, outputs/). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** A pull request by its name in its host's words: PR #142. */
interface Named {
  readonly short: string
  readonly prefix: string
  readonly number: number
}

/** A repository whose work was merged here, as far as its sentence reads it. */
interface Merged {
  readonly branch: string
  readonly remote: string | null
  readonly ahead: number
}

/** Where each was merged, and the remotes they were pushed to. */
const intoOf = (merged: ReadonlyArray<Merged>) => [...new Set(merged.map((one) => one.branch))].join(' and ')
const remotesOf = (merged: ReadonlyArray<Merged>) => [
  ...new Set(merged.flatMap((one) => (one.remote === null ? [] : [one.remote.slice(0, one.remote.indexOf('/'))]))),
]

/** A couple of files by name, the rest counted: a.ts, b.ts and 3 more. */
const fewOf = (files: ReadonlyArray<string>) => {
  const names = files.map((file) => file.slice(file.lastIndexOf('/') + 1))
  return names.length <= 2 ? names.join(' and ') : `${names.slice(0, 2).join(', ')} and ${number(names.length - 2)} more`
}

const commits = (n: number) => plural(n, { one: 'Push 1 commit', other: `Push ${number(n)} commits` })

const outputs = {
  /** Over what it is: a change, or what another task made. */
  story: (change: boolean) => (change ? 'What changed' : 'What it made'),
  /** Work with no pull request, its host not connected: what connecting it gives, beside the button that does. */
  connectFirst: (host: string) => `Althar opens its pull request once ${host} is connected.`,
  connectShip: (host: string) => `Connect ${host} to ship these commits.`,
  connect: (host: string) => `Connect ${host}`,
  /** Work with no pull request, where Althar can tell no code host for it: why it can only merge here or push, by its remote. */
  noHost: (remote: string | null) =>
    remote === null
      ? 'No code host: this repository has no remote Althar can open a pull request on.'
      : `No code host: ${remote} isn’t on a host Althar can open a pull request on.`,
  closed: (change: Named, host: string) => `${change.short} ${change.prefix}${change.number} was closed on ${host}.`,
  accept: (n: number) => (n > 2 ? `Accept and merge all ${number(n)}` : n === 2 ? 'Accept and merge both' : 'Accept and merge'),
  /** In a task of several, what is left of it once some merged: by name. */
  acceptLeft: (names: ReadonlyArray<string>) => `Accept and merge ${list(names)}`,
  /** Only the first of those left, the one the others build on. */
  mergeOnly: (repository: string) => `Merge ${repository} only`,
  mergeWithoutQueue: (repository: string) => `Merge ${repository} without queue`,
  /** What else can be done, each repository on its own: the menu beside the press, read out. */
  eachAlone: 'Each on its own',
  markReady: 'Mark ready for review',
  markReadyIn: (repository: string) => `Mark ${repository} ready for review`,
  /** Every draft of a task of several, or as many as are drafts where others aren't. */
  markAllReady: (n: number, all: boolean) =>
    all ? (n === 2 ? 'Mark both ready for review' : `Mark all ${number(n)} ready for review`) : `Mark ${number(n)} drafts ready for review`,
  /** Opening a pull request from here opens a draft: its lead's work may not be done. */
  openChange: 'Open a draft pull request',
  openNewChange: 'Open a new draft pull request',
  /** One of the task's earlier pull requests, before its latest: merged or closed. In a task of several repositories, by its own. */
  earlier: (change: Named & { readonly state: 'open' | 'merged' | 'closed' }, host: string, repository: string | undefined) => {
    const state = { open: 'open', merged: 'merged', closed: 'closed' }[change.state]
    return `Before this: ${repository === undefined ? '' : `${repository} `}${change.short} ${change.prefix}${change.number}, ${state} on ${host}.`
  },
  /** Commits after its last pull request merged or closed, in none yet. */
  /** In a task of several repositories, by none: they may be in a repository that has had no pull request yet. */
  unshipped: (n: number, change: Named | undefined) => {
    const after = change === undefined ? '' : ` after ${change.short} ${change.prefix}${change.number}`
    return plural(n, {
      one: `One commit${after} isn’t in a pull request yet.`,
      other: `${number(n)} commits${after} aren’t in a pull request yet.`,
    })
  },
  push: commits,
  pushTo: (n: number, repository: string) => `${commits(n)} to ${repository}`,
  /** Beside the commits its remote doesn't have: its branch, pushed alone, with the person's own git. */
  pushBranch: (remote: string) => `Push to ${remote}`,
  /** The remotes of several repositories, by name, in that press. */
  remotes: (names: ReadonlyArray<string>) => names.join(', '),
  openOn: (host: string) => `Open on ${host}`,
  /** A pull request's own link on its card, read out. */
  openOnHost: (name: string, host: string) => `Open ${name} on ${host}`,
  /** Where merging here conflicts: in a task of several, the repository's branch, else the branch alone. */
  conflicts: (repository: string | null, branch: string, files: ReadonlyArray<string>) =>
    `It conflicts with ${repository === null ? branch : `${repository}’s ${branch}`} in ${fewOf(files)}.`,
  /** Merging here stays on the computer the task is on (this Mac, or its home): the button says so, under what isn't pushed. */
  mergeHere: (label: string, where: string) => `${label} on ${where}`,
  /** Merged and pushed, with nothing left between it and its base: said in a line. */
  mergedAll: (merged: ReadonlyArray<Merged>, where: string) => {
    const into = intoOf(merged)
    const remotes = remotesOf(merged).join(' and ')
    return remotes === '' ? `Merged into ${into} on ${where}.` : `Merged into ${into}, and pushed to ${remotes}.`
  },
  /** Merged here: whether its remote has it yet. */
  merged: (merged: ReadonlyArray<Merged>, where: string) => {
    const into = intoOf(merged)
    const names = remotesOf(merged)
    const remotes = names.join(' and ')
    if (merged.some((one) => one.ahead > 0))
      return `Into ${into} on ${where}. ${remotes} ${names.length > 1 ? 'don’t' : 'doesn’t'} have it yet.`
    // Only on this computer, as the project is: merged is all there is to say.
    if (merged.every((one) => one.remote === null)) return `Into ${into} on ${where}.`
    return `Into ${into}, and pushed to ${remotes}.`
  },
  pushHere: (merged: ReadonlyArray<Merged>) => {
    const behind = merged.filter((one) => one.ahead > 0 && one.remote !== null)
    const [only] = behind
    return behind.length === 1 && only !== undefined
      ? `Push ${only.branch} to ${only.remote?.slice(0, only.remote.indexOf('/')) ?? ''}`
      : 'Push to each remote'
  },
  resolve: 'Ask the lead to resolve it',
  /** A repository only on this computer, put on a host from its card: the menu of where. */
  putOn: 'Push to…',
  putOnLabel: 'Put it on a host',
  newOn: (thing: string, host: string) => `A new ${thing} on ${host}`,
  connectFor: (host: string) => `Connect ${host}…`,
  /** A branch parted from its pull request: what puts it right, the lead merging what each has. */
  askLead: 'Ask the lead to merge',
  askingLead: 'Asking the lead…',
}

/** What went wrong with an action on Outputs, in its card (Failure.tsx). */
const failure = {
  retry: 'Try again',
  details: 'Details',
  hideDetails: 'Hide details',
}

/** Ship on the task's Change card: where it is on its route (outputs/ShipControl.tsx). */
const shipControl = {
  commits: (n: number) => plural(n, { one: '1 commit', other: `${number(n)} commits` }),
  newPullRequest: 'a new pull request',
  reviewing: 'Reviewing',
  settling: 'Fixing what the review found',
  pushing: (commits: string) => `Pushing ${commits}`,
  markingReady: 'Marking ready',
  merging: 'Merges once checks pass',
  bent: 'Main here needs an approval from someone else, so it stops at Ready for review.',
  /** Its pull request in the merge queue, which locks its branch: Ship takes it out before it pushes. */
  queued: (pr: string) => `${pr} is in the merge queue, which locks its branch. Ship takes it out of the queue, then pushes.`,
  /** Its pull request waiting to merge once its checks pass: new commits call that merge off. */
  mergeWaits: (pr: string) => `${pr} waits to merge once its checks pass. Shipping new commits calls that merge off.`,
}

/** A task's outputs before it has made anything (outputs/NoOutputsView.tsx). */
const noOutputs = {
  yet: 'Nothing changed yet',
  none: 'Nothing changed',
  working: (lead: string) => `What ${lead} changes shows here as it goes.`,
  planned: 'It starts when its plan does. What its lead changes shows here.',
  stopped: (lead: string) => `${lead} stopped before changing anything. Tell it to carry on in the conversation.`,
  ended: 'It ended without changing a file. What it found is in the conversation.',
}

/** The task's screenshots on its pull request (outputs/ScreenshotsOnPullRequest.tsx). */
const screenshots = {
  /** A pull request by name, as the line and the button say it: PR #142. */
  named: (change: Named) => `${change.short} ${change.prefix}${change.number}`,
  /** Where the screenshots go, in the sheet: a comment on kestrel/api #142. */
  destination: (change: { readonly repository: string; readonly prefix: string; readonly number: number }) =>
    `a comment on ${change.repository} ${change.prefix}${change.number}`,
}

/**
 * What the task's diff is measured from, as its Changes view says it (outputs/diffRange.ts): each round by what it was
 * asked, in the menu (`label`) and as the "since" of the line that says how much the diff holds (`since`); and why a
 * point isn't offered.
 */
const findings = (count: number) => plural(count, { one: '1 finding', other: `${number(count)} findings` })
const lineComments = (count: number) => plural(count, { one: '1 comment', other: `${number(count)} comments` })
const diffRange = {
  /** The person's comments on lines, sent with no words of their own. */
  yourComments: (count: number) => `You: ${lineComments(count)} on lines`,
  sinceYourComments: (count: number) => `since your ${lineComments(count)}`,
  /** What the person asked. */
  yourWords: (text: string) => `You: ${text}`,
  sinceWords: (text: string) => `since “${text}”`,
  review: 'Review',
  sinceReview: 'since the review',
  reviewFindings: (count: number) => `Review: ${findings(count)}`,
  sinceReviewFindings: (count: number) => `since the review’s ${findings(count)}`,
  /** A round of a kind this window doesn't know. */
  round: 'A round',
  sinceRound: 'since a round',
  /** Why a point isn't offered. */
  missing: {
    local: 'Only the whole change: Althar keeps no turns’ files in a folder of your own.',
    unkept: 'Some points aren’t offered: Althar didn’t keep the files of their turns.',
    moved: 'Some points aren’t offered: the task’s folders moved since.',
    gone: 'Only the whole change: one of the task’s folders is gone, so what changed in it since can’t be read.',
    other: 'Some points aren’t offered here.',
  },
}

export const made = { outputs, failure, shipControl, noOutputs, screenshots, diffRange }
