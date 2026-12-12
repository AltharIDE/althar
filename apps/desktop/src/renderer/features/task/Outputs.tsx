import type { ChangeSummary, ChangedFile, TaskRepositoryMerged, ThreadSnapshot } from '@althar/contracts'
import { doing, type Doing } from './outputs/actions'
import { Failure } from './Failure'
import type { ErrorMore, MergeBlocked } from './useTask'
import { BrandMark, type Brand, ChangeState, CheckState, modKey } from '@althar/ui/foundations'
import {
  ChangeSet,
  ChangeTrack,
  type ChangeReview,
  ChecksWait,
  type ChecksWaitCheck,
  type PullRequest,
  type TrackStanding,
  type TrackStop,
  UsageCard,
  WhatItMade,
} from '@althar/ui/outputs'
import { Button, LinkButton, Menu, MenuItem, MergeButton, mergeButtonText, SplitButton } from '@althar/ui/primitives'
import type { ReactNode } from 'react'

import { type NameModel, useModelNames, useProviderNames } from '../../shared/models/modelNames'
import { usageLines, useUsageOpen } from '../../shared/models/usage'
import { checkOf } from '../../shared/tasks/checks'
import { hasOutcome, outcomeOf } from '../../shared/tasks/outcome'
import { mergeHereLabel } from '../../shared/merges/mergeHere'
import { type MergeStanding, shownQueued } from '../../data/merges'
import { changeNoun, productBrand, productName } from '../../shared/words/products'
import { offersMergeWhenGreen, personPushes } from '../../shared/tasks/standing'
import { commitsToShip } from '../../shared/tasks/shipping'
import { openHostPage } from '../../shared/window/links'
import s from './Task.module.css'
import { useHomeName } from '../../shared/words/homeName'
import { ScreenshotsOnPullRequest, screenshotsTarget } from './outputs/ScreenshotsOnPullRequest'
import { type ShipModel, ShipControl, text as shipText } from './outputs/ShipControl'
import { shipCalledOff, shipNow } from './outputs/mergeWait'

/*
 * A task's outputs, as wide as the window: what it made on the left, what
 * it changed on the right, held in view as the left scrolls. What it made:
 * what it is, in the words its pull request says it, its pictures as it is
 * now, and what its lead couldn't check before what it did. What it changed,
 * for deciding on it: its pull requests, merged on their host when it is
 * accepted, up to the heads shown, and its repositories whose work ended on
 * its branch, which merge here. Pull requests in several repositories are one
 * track, in the order they merge, each with where it stands and its checks:
 * accepting merges each once the one before has landed. Each card says where it stands and holds the
 * one thing to press now: accept it, push what the lead committed since,
 * mark a draft ready, open its draft pull request, or connect the host that
 * opens one. Asking for changes is a word to the lead in the conversation. A
 * branch its pull request won't take a plain push of says why, and offers
 * what puts it right. Work with no pull request is its branch by name, what
 * of it isn't pushed, and its files, from the first commit; Althar opens its
 * draft pull request whenever no agent is at work on it, its host connected,
 * and the host's own page for one is offered only where it isn't, beside
 * connecting it. A task that went back to
 * work after its pull request merged or closed shows its latest pull
 * request, the earlier ones under it, and offers a new one for the commits
 * that are in none yet (ADR-034). With nothing it made to read beside it,
 * what it changed is a column as wide as the conversation, in the middle.
 */

export const text = {
  /** Over what it is: a change, or what another task made. */
  story: (change: boolean) => (change ? 'What changed' : 'What it made'),
  /** Work with no pull request, its host not connected: what connecting it gives, beside the button that does. */
  connectFirst: (host: string, noun: string, several: boolean) =>
    `Althar opens and follows ${several ? `their ${noun}s` : `its ${noun}`} once ${host} is connected.`,
  /** In a task of several, what a repository with no pull request needs before one can open: by its remote. */
  onlyHere: 'Only on this computer',
  notPushed: 'Not pushed yet',
  unpushed: (n: number) => (n === 1 ? '1 commit not pushed' : `${n} commits not pushed`),
  /** Merging here refused for what the person has in their checkout: the ways on, beside why. */
  openCheckout: 'Open a terminal there',
  connectInstead: (host: string) => `Connect ${host} instead`,
  openChangeInstead: (noun: string) => `Open a ${noun} instead`,
  connectShip: (host: string) => `Connect ${host} to ship these commits.`,
  connect: (host: string) => `Connect ${host}`,
  /** Work with no pull request, where Althar can tell no code host for it: why it can only merge here or push, by its remote. */
  noHost: (remote: string | null) =>
    remote === null
      ? 'No code host: this repository has no remote Althar can open a pull request on.'
      : `No code host: ${remote} isn’t on a host Althar can open a pull request on.`,
  closed: (change: ChangeSummary, host: string) => `${change.short} ${change.prefix}${change.number} was closed on ${host}.`,
  accept: (n: number) => (n > 2 ? `Accept and merge all ${n}` : n === 2 ? 'Accept and merge both' : 'Accept and merge'),
  /** In a task of several, what is left of it once some merged: by name. */
  acceptLeft: (names: ReadonlyArray<string>) => `Accept and merge ${andOf(names)}`,
  /** Only the first of those left, the one the others build on. */
  mergeOnly: (repository: string) => `Merge ${repository} only`,
  mergeWithoutQueue: (repository: string) => `Merge ${repository} without queue`,
  /** What else can be done, each repository on its own: the menu beside the press, read out. */
  eachAlone: 'Each on its own',
  markReady: 'Mark ready for review',
  markReadyIn: (repository: string) => `Mark ${repository} ready for review`,
  /** Every draft of a task of several, or as many as are drafts where others aren't. */
  markAllReady: (n: number, all: boolean) =>
    all ? (n === 2 ? 'Mark both ready for review' : `Mark all ${n} ready for review`) : `Mark ${n} drafts ready for review`,
  /** Opening a pull request from here opens a draft: its lead's work may not be done. */
  openChange: 'Open a draft pull request',
  openNewChange: 'Open a new draft pull request',
  /** One of the task's earlier pull requests, before its latest: merged or closed. In a task of several repositories, by its own. */
  earlier: (change: ChangeSummary, host: string, repository: string | undefined) =>
    `Before this: ${repository === undefined ? '' : `${repository} `}${change.short} ${change.prefix}${change.number}, ${change.state === 'open' ? 'open' : change.state} on ${host}.`,
  /** Commits after its last pull request merged or closed, in none yet. */
  /** In a task of several repositories, by none: they may be in a repository that has had no pull request yet. */
  unshipped: (n: number, change: ChangeSummary | undefined) =>
    `${n === 1 ? 'One commit' : `${n} commits`}${change === undefined ? '' : ` after ${change.short} ${change.prefix}${change.number}`} ${n === 1 ? 'isn’t' : 'aren’t'} in a pull request yet.`,
  push: (n: number) => (n === 1 ? 'Push 1 commit' : `Push ${n} commits`),
  pushTo: (n: number, repository: string) => `${n === 1 ? 'Push 1 commit' : `Push ${n} commits`} to ${repository}`,
  /** Beside the commits its remote doesn't have: its branch, pushed alone, with the person's own git. */
  pushBranch: (remote: string) => `Push to ${remote}`,
  openOn: (host: string) => `Open on ${host}`,
  conflicts: (into: string, files: string) => `It conflicts with ${into} in ${fewOf(files.split(', '))}.`,
  /** Merging here stays on the computer the task is on (this Mac, or its home): the button says so, under what isn't pushed. */
  mergeHere: (label: string, where: string) => `${label} on ${where}`,
  /** Merged and pushed, with nothing left between it and its base: said in a line. */
  mergedAll: (merged: ReadonlyArray<TaskRepositoryMerged>, where: string) => {
    const into = [...new Set(merged.map((one) => one.branch))].join(' and ')
    const remotes = [...new Set(merged.flatMap((one) => (one.remote === null ? [] : [one.remote.slice(0, one.remote.indexOf('/'))])))].join(
      ' and ',
    )
    return remotes === '' ? `Merged into ${into} on ${where}.` : `Merged into ${into}, and pushed to ${remotes}.`
  },
  /** Merged here: whether its remote has it yet. */
  merged: (merged: ReadonlyArray<TaskRepositoryMerged>, where: string) => {
    const into = [...new Set(merged.map((one) => one.branch))].join(' and ')
    const names = [...new Set(merged.flatMap((one) => (one.remote === null ? [] : [one.remote.slice(0, one.remote.indexOf('/'))])))]
    const remotes = names.join(' and ')
    if (merged.some((one) => one.ahead > 0))
      return `Into ${into} on ${where}. ${remotes} ${names.length > 1 ? 'don’t' : 'doesn’t'} have it yet.`
    // Only on this computer, as the project is: merged is all there is to say.
    if (merged.every((one) => one.remote === null)) return `Into ${into} on ${where}.`
    return `Into ${into}, and pushed to ${remotes}.`
  },
  pushHere: (merged: ReadonlyArray<TaskRepositoryMerged>) => {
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
  diffKey: modKey('D'),
}

/** A pull request's needs with its branch parted from it: its push line crossed, as nothing on it goes up plainly. */
const partedNeeds = (needs: NonNullable<ChangeSummary['needs']>): NonNullable<ChangeSummary['needs']> => {
  const crossed = { kind: 'pushed', state: 'unmet', have: 0 } as const
  return needs.some((need) => need.kind === 'pushed') ? needs.map((need) => (need.kind === 'pushed' ? crossed : need)) : [crossed, ...needs]
}

/**
 * Where merging here conflicts, as Althar says it ("web: README.md; api:
 * a.ts" in a task of several, the files alone in one), with the branch each
 * merges into.
 */
export const conflictsOf = (conflict: string, here: ReadonlyArray<{ readonly name: string; readonly branch: string }>) =>
  conflict.split('; ').map((part) => {
    const at = part.indexOf(': ')
    const repository = at > 0 ? here.find((one) => one.name === part.slice(0, at)) : undefined
    return repository === undefined
      ? { name: null, branch: here[0]?.branch ?? 'main', files: part }
      : { name: repository.name, branch: repository.branch, files: part.slice(at + 2) }
  })

/** A couple of files by name, the rest counted: a.ts, b.ts and 3 more. */
const fewOf = (files: ReadonlyArray<string>) => {
  const names = files.map((file) => file.slice(file.lastIndexOf('/') + 1))
  return names.length <= 2 ? names.join(' and ') : `${names.slice(0, 2).join(', ')} and ${names.length - 2} more`
}

/** A repository by its name alone: `web` for `kestrel/web`. */
const nameOf = (repository: string) => repository.slice(repository.lastIndexOf('/') + 1)

/** Names in a sentence: api, web and docs. */
const andOf = (names: ReadonlyArray<string>) =>
  names.length <= 2 ? names.join(' and ') : `${names.slice(0, -1).join(', ')} and ${names.at(-1) ?? ''}`

/** The files under a repository's folder, in a task of several, where each path starts with its name; all of them in a task of one. */
const filesIn = (files: ReadonlyArray<ChangedFile>, name: string, several: boolean) =>
  (several ? files.filter((file) => file.path.startsWith(`${name}/`)) : files).map((file) => ({
    path: file.path,
    add: file.add,
    del: file.del,
  }))

/** The model a reviewer ran on, as the plan named it. */
type CheckRun = NonNullable<ChangeSummary['checks']>['list'][number]

const failedRun = (run: CheckRun) => run.state === 'failed' || run.state === 'cancelled'
const runningRun = (run: CheckRun) => run.state === 'queued' || run.state === 'running'

/** A tick for runs counted as one, as the requirement counts them: failed if one did, to come while one runs or none has started, else done. */
const tickOf = (name: string, runs: ReadonlyArray<CheckRun>): ChecksWaitCheck => ({
  name,
  state: runs.some(failedRun) ? 'failed' : runs.length === 0 ? 'queued' : runs.some(runningRun) ? 'running' : 'passed',
})

/**
 * What Merge when checks pass waits on, counted as the host's checks requirement counts it (`MergeNeed`, the one that gates
 * merging, `checksNeedOf` in the runtime): where it names the required checks, even none, a tick for each name, done once
 * every run of it is; where it doesn't name them, a tick for each run. Its `have` and `need` say how many, the ticks
 * agreeing with them; nothing counted where the host doesn't say.
 */
const checksWaitOf = (change: ChangeSummary): { checks: ReadonlyArray<ChecksWaitCheck>; have?: number; need?: number } => {
  const need = change.needs?.find((one) => one.kind === 'checks')
  if (need === undefined || need.state === 'unknown' || need.need === undefined) return { checks: [] }
  const runs = change.checks?.list ?? []
  const checks =
    need.required === undefined
      ? runs.map((run) => tickOf(run.name, [run]))
      : need.required.map((name) =>
          tickOf(
            name,
            runs.filter((run) => run.name === name),
          ),
        )
  return { checks, have: need.have ?? 0, need: need.need }
}

const reviewModelOf = (snapshot: ThreadSnapshot, agentId: string) =>
  snapshot.task.steps.find((step) => step.key === 'review' && step.agentId === agentId)?.model ?? null

/** What its last review said, and who reviewed it, over all its rounds; its words are in the conversation. */
const reviewOf = (snapshot: ThreadSnapshot, named: NameModel): ChangeReview | undefined => {
  const reviews = snapshot.items.flatMap((item) => (item.kind === 'step_result' && item.content.step === 'review' ? [item] : []))
  const last = reviews.at(-1)
  if (last === undefined) return undefined
  const by = [...new Set(reviews.flatMap((item) => (item.content.agentId === null ? [] : [item.content.agentId])))]
  return {
    // A review after a merge whose findings the project's rule keeps in the thread (none major) asked for nothing.
    state: last.content.verdict === 'changes_requested' && last.content.afterMerge?.kept !== true ? CheckState.Failed : CheckState.Passed,
    by: by.map((id) => named(id, reviewModelOf(snapshot, id))),
  }
}

export function Outputs({
  snapshot,
  pending,
  doing: acting = null,
  error,
  errorMore = null,
  onAccept,
  onMergeHere,
  onOpenChange,
  onPush,
  ship,
  onMarkReady,
  onMarkAllReady,
  merging = null,
  mergeRefused = null,
  mergeStanding,
  mergeAwaits,
  whenGreen,
  onPostScreenshots,
  onOpenFile,
  conflict = null,
  onResolve,
  onPushHere,
  onPushBranch,
  onConnect,
  mergeBlocked = null,
  onOpenCheckout,
  refused = null,
  onBringIn,
  putOnHost,
}: {
  snapshot: ThreadSnapshot
  pending: boolean
  /** Which action is on its way, where one is: only its button shows as working; the others wait. */
  doing?: Doing | null
  error: string | null
  /** Where the error is a failed push, or git's: why, for its way out, and all git said, for Details. */
  errorMore?: ErrorMore | null
  /** The files merging it here conflicts in, after a merge refused for that. */
  conflict?: string | null
  /** Asks the lead to bring its branch up to date, settling the conflict. */
  onResolve?: () => void
  /** Pushes what it merged here to the remotes its branches follow. */
  onPushHere?: () => void
  /**
   * Pushes its branch to its repositories' remotes, with the person's own git, no connection needed; given `open`, only that
   * repository's (by its slug), then opens its page, the host's own for a new pull request from it, where Althar can't open one.
   */
  onPushBranch: (open?: { readonly repository: string; readonly url: string }) => void
  /** Opens where the project's code host is connected. */
  onConnect: () => void
  /** The error is a merge here refused for what the person has in their own checkout, in that repository (by its slug): the way on is offered beside it. */
  mergeBlocked?: MergeBlocked | null
  /** Opens a terminal in the checkout that holds a merge here back: of that repository (the first where null), the working tree that has that branch. */
  onOpenCheckout?: (blocked: MergeBlocked) => void
  /**
   * For a task whose one repository is only on this computer: the code hosts
   * it can go on (connected, or to connect first), and, once one is chosen,
   * the form that puts it there, in the branch card's place.
   */
  putOnHost?: {
    readonly hosts: ReadonlyArray<{
      readonly id: string
      readonly name: string
      readonly brand: Brand
      readonly thing: string
      readonly connected: boolean
    }>
    readonly onPut: (id: string) => void
    readonly putting: ReactNode | null
  }
  /**
   * Accepts its pull requests: each merged on its host in turn, at the head shown, the next once the one before has landed,
   * stopping at the first refused.
   */
  onAccept: (changes: ReadonlyArray<{ readonly head: string; readonly url: string; readonly bypassQueue?: boolean }>) => void
  /** Of its pull requests being accepted in turn, the one merging now, by its address. */
  merging?: string | null
  /** The pull request whose merge the error is about, by its address: said on its own part of the card. */
  mergeRefused?: string | null
  /** Where the merge of its pull request at this address stands from the press on: shown in Merge's place, never Merge again. */
  mergeStanding?: (url: string) => MergeStanding | null
  /** Whether it merges later in a press under way, wherever pressed, once the one before it lands: waiting, nothing to press. */
  mergeAwaits?: (url: string) => boolean
  /**
   * Merge when checks pass, for its one pull request while only its checks, still running, stand in the way: pressed, it
   * waits, and merges once they pass; Don't merge takes it out again. Without it, nothing is offered for it.
   */
  whenGreen?: {
    readonly waiting: (change: ChangeSummary) => boolean
    /** Why it came back without merging, or why the press was refused. */
    readonly back: (change: ChangeSummary) => string | null
    readonly onPress: (url: string, head: string) => void
    readonly onLeave: (url: string) => void
    /** Its Ship goes as far as merged: it merges them itself, so Merge when checks pass isn't offered beside it. */
    readonly shipMerges?: boolean
    /** Its Ship waits to merge, its home not saying on which of several: one wait for the task, called off by `onLeaveShip`. */
    readonly shipWaitsUnnamed?: boolean
    readonly onLeaveShip?: () => void
  }
  onMergeHere: () => void
  onOpenChange: () => void
  onPush: (head: string, url: string) => void
  /**
   * Ship: what waits on its branch goes up on its route, the one chosen for this Ship else its own, which reaches as far as
   * a merge, so no Merge or Push is offered beside it; without it, nothing is offered for it here.
   */
  ship?: ShipModel
  /** The pull request a push was refused by for commits on it that aren't here, by its address. */
  refused?: string | null
  /** Has the lead merge a pull request's commits into its branch, so a plain push works. */
  onBringIn: (url: string) => void
  onMarkReady: (url: string) => void
  /** Marks each of these drafts ready for review, in turn. */
  onMarkAllReady: (urls: ReadonlyArray<string>) => void
  /**
   * Puts the screenshots What it looks like shows in the comment on the pull
   * request at `url`, without the views left out (ADR-077): null once
   * they're up, else what went wrong. Without it, nothing is offered.
   */
  onPostScreenshots?: (url: string, leftOut: ReadonlyArray<string>) => Promise<string | null>
  /** Opens what it changed over the whole window, on a file or the first. */
  onOpenFile: (path?: string) => void
}) {
  const { task } = snapshot
  const named = useModelNames()
  const nameProvider = useProviderNames()
  // Where a merge here lands: this Mac, or the home the window is on.
  const { name: where } = useHomeName()
  // What it used of each account its agents ran on, closed until the person opens it, then open on every task (ADR-084).
  const usage = usageLines(snapshot.usage, named, nameProvider)
  const [usageOpen, setUsageOpen] = useUsageOpen()
  // Finished: waiting in Needs you, or kept for later, where what waits to be accepted or shipped stays offered.
  const ready = task.phase === 'ready' || task.phase === 'kept'
  const review = reviewOf(snapshot, named)
  // Its latest pull request in each repository, the open one else the newest; the others came before them.
  const { latest, earlier } = latestOf(task.changes)
  const open = latest.filter((change) => change.state !== 'closed')
  const closed = latest.filter((change) => change.state === 'closed')
  // Commits after its last pull request, in none yet: a new one opens for them, as the person says.
  const shipping = ready && task.unshipped != null && task.unshipped.commits > 0 && snapshot.host?.connected === true
  // Held for Ship, or the first/new pull request its ending now asks for: Ship sends what waits, after its review, in place
  // of Push and of opening a new pull request directly. Offered once
  // the task is ready; while Ship's review reads them, or the lead is at work again, they still wait for it, so no Push either.
  const held = task.held
  const toShip = commitsToShip(task)
  const waitsForShip = held !== undefined || toShip > 0
  // Its repositories: those with a pull request, those still to merge here, and those merged here already.
  const several = open.length + task.here.length + task.merged.length > 1
  const [first] = open
  // Each card is read out by the task's title, as what it changed; and opens what it changed, or a file of it.
  const files = { onReviewDiff: () => onOpenFile(), diffKey: text.diffKey, onOpenFile }
  const label = { label: task.title }
  // What went wrong, in the card it went wrong in: Try again where that may be all it takes, and all git said behind Details.
  // Connecting, where it changes how the work goes up, is the branch card's own action already.
  const failure = (onRetry?: () => void) =>
    error === null
      ? {}
      : {
          error: <Failure message={error} more={errorMore} onRetry={onRetry} />,
        }
  // Only the button pressed shows as working; while it does, the others wait.
  const pressed = (key: Doing) => ({ busy: acting === key, disabled: pending && acting !== key })

  // A branch its pull request won't take a plain push of, as Althar counts it or as a push just found: said, with what puts it right, not pushed.
  const parted = open.flatMap((one) =>
    one.state !== 'open' || one.localHead === null
      ? []
      : one.diverged !== null
        ? [{ change: one, ...one.diverged }]
        : refused === one.url
          ? [{ change: one, kind: 'moved' as const, local: one.unpushed, onPullRequest: null }]
          : [],
  )
  const pushes = open.filter(
    (one) => one.state === 'open' && one.unpushed > 0 && one.localHead !== null && !parted.some((p) => p.change.url === one.url),
  )
  // Parted, its one line on its card says so, with the one press that puts it right: the lead merging what each has.
  // Asking, it says so from the press, and takes no second one.
  const partedFrom = (one: ChangeSummary) =>
    parted.some((p) => p.change.url === one.url) ? (
      <LinkButton aria-busy={acting === doing.bringIn(one.url)} disabled={pending} onClick={() => onBringIn(one.url)}>
        {acting === doing.bringIn(one.url) ? text.askingLead : text.askLead}
      </LinkButton>
    ) : undefined
  const drafts = open.filter((one) => one.state === 'open' && one.draft)
  const openNew = !waitsForShip && shipping && (
    <Button key="new" variant="signal" {...pressed(doing.openChange)} onClick={onOpenChange}>
      {text.openNewChange}
    </Button>
  )
  // Its one merge wait (Merge when checks pass, or Ship waiting to merge), its checks still running: Ship, at its merge
  // stop, sinks into the card while it waits, and the wait under it says what's left, with Don't merge.
  const waitsOnChecks = (one: ChangeSummary) => one.state === 'open' && one.queued !== true && whenGreen?.waiting(one) === true
  // Ship under way, as the runtime says it or as pressed here: the same button, greyed at its stop, and nothing beside it.
  // Its merge called off at its merge stop, nothing of it is left to show while it ends: the pull request stands as it is.
  const shipUnder = ship === undefined ? null : (task.shipping ?? ship.shipPressed)
  const shipOff = ship !== undefined && shipCalledOff(shipNow(task, ship.shipPressed, ship.shipRerouted))
  const shipAction = shipOff ? null : ship !== undefined && shipUnder !== null ? (
    <ShipControl key="ship" snapshot={snapshot} model={ship} waiting={open.some(waitsOnChecks) || whenGreen?.shipWaitsUnnamed === true} />
  ) : !waitsForShip ||
    !(ready || task.phase === 'stopped') ||
    snapshot.session?.turnRunning === true ||
    ship === undefined ||
    (toShip > 0 && snapshot.host == null) ? null : toShip > 0 && snapshot.host?.connected === false ? (
    <Button key="connect" variant="signal" onClick={onConnect}>
      {text.connect(snapshot.host.name)}
    </Button>
  ) : (
    <ShipControl key="ship" snapshot={snapshot} model={ship} disabled={pending && acting !== doing.ship} />
  )

  // Its pull requests, as one change: merged once all are, a draft while any is, else ready to accept.
  const change =
    first === undefined
      ? null
      : (() => {
          const state = open.every((one) => one.state === 'merged')
            ? ChangeState.Merged
            : open.some((one) => one.state === 'open' && one.draft)
              ? ChangeState.Draft
              : // In its queue as read, or as pressed: going into it, it is there once Merge has answered the press.
                shownQueued(task.changes) || (open.length === 1 && mergeStanding?.(first.url) === 'queued')
                ? ChangeState.Queued
                : ChangeState.Ready
          const brand = productBrand(first.product)
          const prs: PullRequest[] = open.map((one) => ({
            repo: one.repository,
            number: one.number,
            url: one.url,
            // Under its repository's folder here, which needn't be named as the host names it.
            files: filesIn(task.files, one.slug ?? nameOf(one.repository), several),
          }))
          const checked = open.some((one) => one.checks != null)
          // What the lead committed since goes up first: accepting merges what the pull request has.
          // Unshipped commits belong to repositories without an open PR, so they don't hold a sibling's published PR back.
          // Merge still waits on the task's phase (a lead at work, a task stopped), which tests hold; Merge when checks pass below
          // goes by the pull request alone.
          const accepting = (ready || task.mergeable === true) && state === ChangeState.Ready && pushes.length === 0 && held === undefined
          const firstStanding = mergeStanding?.(first.url) ?? null
          if (open.length > 1) return track(accepting, state === ChangeState.Ready)
          // Its checks still running, all that stands in the way: Merge when checks pass in Merge's place, and once pressed,
          // where it stands, with Don't merge beside it (its queue's word, once in it, is the card's own).
          const waitsGreen = whenGreen?.waiting(first) === true
          // By the pull request's own standing, not the task's phase, as the parts menu does.
          const offersGreen =
            whenGreen !== undefined &&
            whenGreen.shipMerges !== true &&
            !waitsGreen &&
            state === ChangeState.Ready &&
            offersMergeWhenGreen(first, {
              merging: firstStanding,
              awaits: mergeAwaits?.(first.url) === true,
              held: held !== undefined,
              waitsOnShip: pushes.length > 0,
            })
          const sentBack = whenGreen?.back(first) ?? null
          // Ship offered while a merge is under way on its pull request: said before it meets it, in its queue (which locks
          // its branch, so Ship takes it out first) or waiting on its checks (which new commits call off).
          const shipNote =
            shipAction === null || shipUnder !== null || first.state !== 'open'
              ? null
              : first.queued === true
                ? shipText.queued(`${first.short} ${first.prefix}${first.number}`)
                : whenGreen?.waiting(first) === true
                  ? shipText.mergeWaits(`${first.short} ${first.prefix}${first.number}`)
                  : null
          const actions: ReactNode[] = [
            ...(shipAction === null ? [] : [shipAction]),
            // Only those Althar held, where the project's rules push the lead's commits on their own (ADR-072); held for Ship, none.
            ...pushes
              .filter((one) => !waitsForShip && personPushes(one))
              .map((one) => (
                <Button
                  key={`push-${one.url}`}
                  variant="signal"
                  {...pressed(doing.push(one.url))}
                  onClick={() => onPush(one.localHead ?? '', one.url)}
                >
                  {several ? text.pushTo(one.unpushed, nameOf(one.repository)) : text.push(one.unpushed)}
                </Button>
              )),
            ...(waitsGreen && whenGreen !== undefined
              ? [
                  first.queued === true ? (
                    <Button key="green" variant="quiet" onClick={() => whenGreen.onLeave(first.url)}>
                      {mergeButtonText.leave}
                    </Button>
                  ) : (
                    <ChecksWait key="green" {...checksWaitOf(first)} onLeave={() => whenGreen.onLeave(first.url)} />
                  ),
                ]
              : offersGreen
                ? [<MergeButton key="green" whenGreen onMerge={() => whenGreen.onPress(first.url, first.head ?? '')} />]
                : []),
            ...(waitsGreen || offersGreen
              ? []
              : accepting && firstStanding === 'merging'
                ? [<MergeButton key="accept" variant="signal" standing="merging" />]
                : accepting
                  ? [
                      <MergeButton
                        key="accept"
                        variant="signal"
                        {...pressed(doing.accept)}
                        // In order, each at the head shown, so one that moved on since isn't merged unseen; the rest wait on a refusal.
                        onMerge={() =>
                          onAccept(open.flatMap((one) => (one.state === 'open' ? [{ head: one.head ?? '', url: one.url }] : [])))
                        }
                        {...(first.canBypassQueue === true
                          ? { onBypassQueue: () => onAccept([{ head: first.head ?? '', url: first.url, bypassQueue: true }]) }
                          : {})}
                      >
                        {text.accept(open.filter((one) => one.state === 'open').length)}
                      </MergeButton>,
                    ]
                  : []),
            ...(first.queued === true && first.canBypassQueue === true && first.unpushed === 0 && held === undefined
              ? // Its bypass under way, wherever pressed: Merging in its place, not the bypass again.
                firstStanding === 'merging'
                ? accepting
                  ? []
                  : [<MergeButton key="queued" variant="signal" standing="merging" />]
                : [
                    <MergeButton
                      key="queued"
                      queued
                      {...pressed(doing.accept)}
                      onBypassQueue={() => onAccept([{ head: first.head ?? '', url: first.url, bypassQueue: true }])}
                    />,
                  ]
              : []),
            // Ship marks them ready where its route goes that far: under way, not Mark ready beside it.
            ...(shipUnder === null ? drafts : []).map((one) => (
              <Button key={`ready-${one.url}`} {...pressed(doing.markReady(one.url))} onClick={() => onMarkReady(one.url)}>
                {several ? text.markReadyIn(nameOf(one.repository)) : text.markReady}
              </Button>
            )),
            ...(openNew === false ? [] : [openNew]),
          ]
          return (
            <ChangeSet
              state={state}
              host={{ name: productName(first.product), ...(brand === undefined ? {} : { brand }) }}
              prs={prs}
              {...(checked ? { checks: open.flatMap((one) => (one.checks?.list ?? []).map(checkOf)) } : {})}
              {...(first.checksWent === undefined ? {} : { went: first.checksWent })}
              {...(first.state !== 'open'
                ? {}
                : partedFrom(first) !== undefined
                  ? { needs: partedNeeds(first.needs ?? []) }
                  : first.needs !== undefined && first.needs.length > 0
                    ? { needs: first.needs }
                    : {})}
              {...(first.state === 'open' && first.target != null ? { target: first.target } : {})}
              {...(shipNote === null ? {} : { note: shipNote })}
              {...(partedFrom(first) === undefined ? {} : { needActions: { pushed: partedFrom(first) } })}
              {...(review === undefined ? {} : { review })}
              {...(actions.length === 0 ? {} : { actions })}
              {...files}
              {...(error === null && sentBack !== null ? { error: sentBack } : failure())}
              text={{
                ...label,
                pr: (n) => `${first.short} ${first.prefix}${n}`,
                named: (repo, n) => `${nameOf(repo)} ${first.prefix}${n}`,
                onHostLabel: (repo, n, on) => `Open ${repo} ${first.prefix}${n} on ${on}`,
              }}
            />
          )
        })()

  /**
   * Several repositories, a pull request in each: one track, in the order they merge, which is the order they opened in and
   * accepting merges them in. Each says where it stands and how its checks do; what can be done is one press for all of them,
   * each one's own a menu away.
   */
  function track(accepting: boolean, standing: boolean) {
    const left = open.filter((one) => one.state === 'open')
    const at = merging === null ? -1 : open.findIndex((one) => one.url === merging)
    const refusedAt = error === null ? null : mergeRefused
    // Merge when checks pass that came back: why, on its own stop, until it is pressed again.
    const backOf = (one: ChangeSummary) => (one.state === 'open' ? (whenGreen?.back(one) ?? null) : null)
    const standingOf = (one: ChangeSummary, i: number): TrackStanding =>
      one.state === 'merged'
        ? 'merged'
        : refusedAt === one.url || backOf(one) !== null
          ? 'refused'
          : // Going into its queue, it is in it once Merge has answered the press, not when the host has.
            mergeStanding?.(one.url) === 'queued'
            ? 'queued'
            : merging === one.url || mergeStanding?.(one.url) === 'merging'
              ? 'merging'
              : (at !== -1 && i > at && acting === doing.accept) || mergeAwaits?.(one.url) === true
                ? 'waiting'
                : one.queued === true
                  ? 'queued'
                  : one.draft
                    ? 'draft'
                    : 'open'
    const stops = open.map((one, i): TrackStop => {
      const brand = productBrand(one.product)
      // Its files are under its repository's folder here, which needn't be named as the host names it.
      const folder = one.slug ?? labelOf(one)
      return {
        name: labelOf(one),
        number: `${one.prefix}${one.number}`,
        url: one.url,
        host: { name: productName(one.product), ...(brand === undefined ? {} : { brand }) },
        standing: standingOf(one, i),
        ...(one.target === undefined ? {} : { target: one.target }),
        ...(one.checks == null ? {} : { checks: one.checks.list.map(checkOf) }),
        ...(one.checksWent === undefined ? {} : { went: one.checksWent }),
        ...(one.conflicts === true ? { conflicts: true } : {}),
        ...(one.state !== 'open' || partedFrom(one) === undefined ? {} : { parted: partedFrom(one) }),
        ...(refusedAt === one.url && error !== null
          ? { refused: error }
          : backOf(one) !== null
            ? // The track says Not merged itself.
              { refused: (backOf(one) ?? '').replace(/^Not merged: /, '') }
            : {}),
        files: filesIn(task.files, folder, true).map((file) => ({ ...file, path: file.path.slice(folder.length + 1) })),
        folder,
      }
    })
    const [next] = left
    const merge = (changes: ReadonlyArray<ChangeSummary>) => onAccept(changes.map((one) => ({ head: one.head ?? '', url: one.url })))
    const bypass = () => (next === undefined ? undefined : onAccept([{ head: next.head ?? '', url: next.url, bypassQueue: true }]))
    // The next to merge, its checks still running, is the one Merge when checks pass schedules, so they still merge in order;
    // pressed, wherever, it waits there with Don't merge beside it, and the rest after it.
    // Its one merge wait is on the next, or on a later one its Ship waits on while the next is in its host's queue.
    const waits = whenGreen === undefined ? undefined : left.find((one) => whenGreen.waiting(one))
    const green =
      next === undefined || whenGreen === undefined ? null : waits === undefined && whenGreen.shipWaitsUnnamed === true ? (
        // Its Ship waits on one of them its home doesn't name: the wait is the task's, and so is Don't merge.
        <ChecksWait key="green" checks={[]} onLeave={() => whenGreen.onLeaveShip?.()} />
      ) : waits !== undefined ? (
        waits.queued === true ? (
          <Button key="green" variant="quiet" onClick={() => whenGreen.onLeave(waits.url)}>
            {mergeButtonText.leave}
          </Button>
        ) : (
          <ChecksWait key="green" {...checksWaitOf(waits)} onLeave={() => whenGreen.onLeave(waits.url)} />
        )
      ) : standing &&
        whenGreen.shipMerges !== true &&
        offersMergeWhenGreen(next, {
          merging: mergeStanding?.(next.url) ?? null,
          awaits: mergeAwaits?.(next.url) === true,
          held: held !== undefined,
          waitsOnShip: pushes.length > 0,
        }) ? (
        <MergeButton
          key="green"
          whenGreen
          aria-label={`${mergeButtonText.whenGreen}: ${labelOf(next)}`}
          onMerge={() => whenGreen.onPress(next.url, next.head ?? '')}
        />
      ) : null
    // The next to merge still in its merge queue holds the rest: nothing to press until it has landed.
    const accept =
      green !== null ? (
        green
      ) : accepting && next !== undefined && next.queued !== true && mergeStanding?.(next.url) == null ? (
        left.length === 1 ? (
          <MergeButton
            key="accept"
            variant="signal"
            {...pressed(doing.accept)}
            onMerge={() => merge(left)}
            {...(next.canBypassQueue === true ? { onBypassQueue: bypass } : {})}
          >
            {left.length === open.length ? text.accept(1) : text.acceptLeft([labelOf(next)])}
          </MergeButton>
        ) : (
          <SplitButton
            key="accept"
            variant="signal"
            moreLabel={text.eachAlone}
            {...pressed(doing.accept)}
            // In order, each at the head shown, so one that moved on since isn't merged unseen; the next once this one landed.
            onClick={() => merge(left)}
            menu={(trigger) => (
              <Menu trigger={trigger} label={text.eachAlone} align="end">
                <MenuItem onSelect={() => merge([next])}>{text.mergeOnly(labelOf(next))}</MenuItem>
                {next.canBypassQueue === true && <MenuItem onSelect={bypass}>{text.mergeWithoutQueue(labelOf(next))}</MenuItem>}
              </Menu>
            )}
          >
            {left.length === open.length ? text.accept(left.length) : text.acceptLeft(left.map((one) => labelOf(one)))}
          </SplitButton>
        )
      ) : next !== undefined && mergeStanding?.(next.url) === 'merging' ? (
        // Pressed, here or anywhere in the window: Merging in its place, never the press again meanwhile.
        <MergeButton key="accept" variant="signal" standing="merging" />
      ) : next?.queued === true && next.canBypassQueue === true && next.unpushed === 0 && held === undefined ? (
        <MergeButton
          key="queued"
          queued
          {...pressed(doing.accept)}
          onBypassQueue={bypass}
          text={{ withoutQueue: text.mergeWithoutQueue(labelOf(next)) }}
        />
      ) : null
    const [draft] = drafts
    const markReady =
      draft === undefined ? null : drafts.length === 1 ? (
        <Button key="ready" {...pressed(doing.markReady(draft.url))} onClick={() => onMarkReady(draft.url)}>
          {text.markReadyIn(nameOf(draft.repository))}
        </Button>
      ) : (
        <SplitButton
          key="ready"
          moreLabel={text.eachAlone}
          {...pressed(doing.markAllReady)}
          onClick={() => onMarkAllReady(drafts.map((one) => one.url))}
          menu={(trigger) => (
            <Menu trigger={trigger} label={text.eachAlone} align="end">
              {drafts.map((one) => (
                <MenuItem key={one.url} onSelect={() => onMarkReady(one.url)}>
                  {text.markReadyIn(labelOf(one))}
                </MenuItem>
              ))}
            </Menu>
          )}
        >
          {text.markAllReady(drafts.length, drafts.length === left.length)}
        </SplitButton>
      )
    const actions: ReactNode[] = [
      ...(shipAction === null ? [] : [shipAction]),
      // Only those Althar held, where the project's rules push the lead's commits on their own (ADR-072); held for Ship, none.
      ...pushes
        .filter((one) => !waitsForShip && personPushes(one))
        .map((one) => (
          <Button
            key={`push-${one.url}`}
            variant="signal"
            {...pressed(doing.push(one.url))}
            onClick={() => onPush(one.localHead ?? '', one.url)}
          >
            {text.pushTo(one.unpushed, labelOf(one))}
          </Button>
        )),
      ...(accept === null ? [] : [accept]),
      ...(markReady === null || shipUnder !== null ? [] : [markReady]),
      ...(openNew === false ? [] : [openNew]),
    ]
    return (
      <ChangeTrack
        stops={stops}
        {...(review === undefined ? {} : { review })}
        {...(actions.length === 0 ? {} : { actions })}
        {...files}
        // A merge refused is said on its own repository's stop.
        {...(refusedAt !== null && open.some((one) => one.url === refusedAt) ? {} : failure())}
        text={label}
      />
    )
  }

  // A merge that conflicts is the lead's to settle: one press asks it.
  const conflicted = (
    <>
      {conflictsOf(conflict ?? '', task.here)
        .map((one) => text.conflicts(one.name === null ? one.branch : `${one.name}’s ${one.branch}`, one.files))
        .join(' ')}{' '}
      <Button size="small" onClick={onResolve}>
        {text.resolve}
      </Button>
    </>
  )

  // Merged here, beside a pull request or not: what is merged, and whether its remote has it, which one press pushes.
  const settledHere = task.here.length === 0 && task.merged.length > 0
  // Nothing left between it and its base, pushed or without a remote: a line says so, with no diff to show.
  const done =
    settledHere && !task.merged.some((one) => one.ahead > 0 && one.remote !== null) && task.files.length === 0 && task.commits === 0
  const local =
    settledHere && !done ? (
      <ChangeSet
        state={ChangeState.Merged}
        note={text.merged(task.merged, where)}
        prs={task.merged.map((repo) => ({ repo: repo.name, files: filesIn(task.files, repo.repository, several) }))}
        {...(review === undefined ? {} : { review })}
        {...files}
        {...(task.merged.some((one) => one.ahead > 0 && one.remote !== null) && onPushHere !== undefined
          ? {
              actions: (
                <Button variant="signal" {...pressed(doing.pushHere)} onClick={onPushHere}>
                  {text.pushHere(task.merged)}
                </Button>
              ),
            }
          : {})}
        {...failure(onPushHere)}
        text={label}
      />
    ) : null

  // Where its branch stands on its repositories' remotes, pushed with the person's own git: what of it they don't have, once
  // they have all said.
  const remotes = task.here.flatMap((repo) => (repo.remote == null ? [] : [repo.remote]))
  const remote =
    remotes.length === 0 || remotes.some((one) => one.ahead === null)
      ? undefined
      : {
          name: [...new Set(remotes.map((one) => one.name))].join(', '),
          pushed: remotes.every((one) => one.pushed),
          ahead: remotes.reduce((sum, one) => sum + (one.ahead ?? 0), 0),
        }

  // Work on its branch: the repositories without a pull request, which merge here once it is ready; before that, its branch so far.
  const branchOnly = first === undefined && task.merged.length === 0 && (task.files.length > 0 || task.commits > 0)
  // Its draft pull request opens whenever no agent is at work on it: done, kept, stopped however, or waiting with no turn running.
  // At work, its run opens it as it ends.
  const idle = (ready || task.phase === 'stopped' || task.phase === 'waiting') && snapshot.session?.turnRunning !== true
  const opening = idle && first === undefined && task.commits > 0
  const host = snapshot.host
  // Opened by Althar on its host, connected; else connecting it is what to do, where Althar knows the host: by its name.
  const opens = opening && host?.connected === true && !waitsForShip
  const connects = opening && host !== null && !host.connected ? host.name : null
  // Where Althar can tell no host for it, the card says so, rather than leave a merge here as all there is.
  const hostless = opening && host === null
  // What its host calls a pull request, before it has one: a merge request on GitLab.
  const noun = changeNoun(host?.product ?? 'github')
  // Merging here refused for what the person has in their own checkout: why, and a terminal there, beside the card's own way
  // by a pull request, which leads it.
  const blockedHere =
    mergeBlocked !== null && error !== null ? (
      <>
        {error}
        {onOpenCheckout !== undefined && (
          <>
            {' '}
            <Button size="small" onClick={() => onOpenCheckout(mergeBlocked)}>
              {text.openCheckout}
            </Button>
          </>
        )}
      </>
    ) : null
  const here =
    task.here.length > 0 || branchOnly
      ? (() => {
          const merging = ready && task.here.length > 0 && toShip === 0
          // Its one repository only on this computer: merged here, unless it's put on a host first, which the card offers quietly.
          const onlyHere = hostless && task.here.length === 1 && task.here[0]?.remote == null && putOnHost !== undefined
          if (onlyHere && putOnHost.putting !== null) return putOnHost.putting
          // Ship, opening its pull request or connecting its host leads the card: merging here is then the quieter choice under it.
          const led = (first === undefined && shipAction !== null) || opens || connects !== null
          const actions: ReactNode[] = [
            ...(onlyHere && putOnHost.hosts.length > 0
              ? [
                  <Menu
                    key="put"
                    label={text.putOnLabel}
                    trigger={
                      <Button trailingIcon="chevronD" disabled={doing.mergeHere === acting}>
                        {text.putOn}
                      </Button>
                    }
                  >
                    {putOnHost.hosts.map((one) => (
                      <MenuItem key={one.id} lead={<BrandMark brand={one.brand} size={14} />} onSelect={() => putOnHost.onPut(one.id)}>
                        {one.connected ? text.newOn(one.thing, one.name) : text.connectFor(one.name)}
                      </MenuItem>
                    ))}
                  </Menu>,
                ]
              : []),
            ...(first === undefined && shipAction !== null
              ? [shipAction]
              : opens
                ? [
                    <Button key="open" variant="signal" {...pressed(doing.openChange)} onClick={onOpenChange}>
                      {closed.length > 0 ? text.openNewChange : text.openChange}
                    </Button>,
                  ]
                : connects !== null
                  ? [
                      <Button key="connect" variant="signal" onClick={onConnect}>
                        {text.connect(connects)}
                      </Button>,
                    ]
                  : []),
            ...(merging
              ? [
                  <Button key="here" variant={led ? 'default' : 'signal'} {...pressed(doing.mergeHere)} onClick={onMergeHere}>
                    {text.mergeHere(mergeHereLabel(task.here, first !== undefined), where)}
                  </Button>,
                ]
              : []),
          ]
          return (
            <ChangeSet
              state={ChangeState.Branch}
              {...(task.branch === null ? {} : { branch: task.branch })}
              {...(connects !== null
                ? { note: waitsForShip ? text.connectShip(connects) : text.connectFirst(connects, noun, task.here.length > 1) }
                : hostless && !onlyHere
                  ? { note: text.noHost(task.here.find((repo) => repo.remote != null)?.remote?.name ?? null) }
                  : {})}
              prs={
                task.here.length > 0
                  ? task.here.map((repo) => {
                      const page = repo.remote?.newPullRequest ?? null
                      // All of the branch on its remote, as it last said: its page opens as it is; else the branch goes up first.
                      const whole = repo.remote?.pushed === true && repo.remote.ahead === 0
                      return {
                        repo: repo.name,
                        files: filesIn(task.files, repo.repository, several),
                        // In a task of several, what each needs, by its remote: so one with no line says why.
                        ...(task.here.length > 1 ? needsOf(repo) : {}),
                        // Where Althar can't open it, the host's own page for one, quietly beside connecting it: opening
                        // it pushes the branch first where its remote lacks some, unless its commits wait for Ship, when
                        // the page waits too rather than show a pull request without them.
                        ...(page === null || host?.connected === true || (!whole && waitsForShip)
                          ? {}
                          : {
                              newPullRequest: {
                                url: page,
                                ...hostOfPage(page, host),
                                ...(whole
                                  ? { onFollow: () => openHostPage(page) }
                                  : {
                                      onOpen: () => onPushBranch({ repository: repo.repository, url: page }),
                                      busy: acting === doing.pushBranch,
                                    }),
                              },
                            }),
                      }
                    })
                  : [{ repo: snapshot.project.name, files: filesIn(task.files, '', false) }]
              }
              {...(remote === undefined ? {} : { remote })}
              uncommitted={task.files.filter((file) => file.uncommitted).length}
              // Pushing it alone, with the person's own git, is quiet, beside the commits it pushes: opening its pull request pushes them too.
              {...(remote === undefined || remote.ahead === 0 || waitsForShip
                ? {}
                : {
                    push: (
                      <Button variant="quiet" size="small" {...pressed(doing.pushBranch)} onClick={() => onPushBranch()}>
                        {text.pushBranch(remote.name)}
                      </Button>
                    ),
                  })}
              {...(first === undefined && review !== undefined ? { review } : {})}
              {...(actions.length === 0 ? {} : { actions })}
              {...files}
              {...(first !== undefined
                ? {}
                : conflict !== null && onResolve !== undefined
                  ? { error: conflicted }
                  : blockedHere !== null
                    ? { error: blockedHere }
                    : failure(() => onPushBranch()))}
              text={label}
            />
          )
        })()
      : null

  const made = outcomeOf(snapshot)
  const telling = hasOutcome(made) || made.checked.length > 0 || made.unverified.length > 0
  // Its screenshots on its pull request, where its host takes them: beside What it looks like.
  const target = screenshotsTarget(open)
  const looksAction =
    target === undefined || onPostScreenshots === undefined ? undefined : (
      <ScreenshotsOnPullRequest change={target} shots={made.shots} onPost={onPostScreenshots} />
    )
  const side = (
    <>
      {change}
      {local}
      {done && <p className={s.quiet}>{text.mergedAll(task.merged, where)}</p>}
      {here}
      {closed.map((one) => (
        <p key={one.url} className={s.quiet}>
          {text.closed(one, productName(one.product))}
        </p>
      ))}
      {earlier.map((one) => (
        <p key={`earlier-${one.url}`} className={s.quiet}>
          {text.earlier(one, productName(one.product), several ? nameOf(one.repository) : undefined)}{' '}
          <a className={s.external} href={one.url} target="_blank" rel="noreferrer">
            {text.openOn(productName(one.product))}
          </a>
        </p>
      ))}
      {shipping && task.unshipped != null && (
        <p className={s.quiet}>
          {text.unshipped(task.unshipped.commits, several ? undefined : latest.findLast((one) => one.state !== 'open'))}
        </p>
      )}
      {/* With no pull request still open to hold it, nor its branch's card, a new one is pressed from here. */}
      {first === undefined && here === null && (shipAction ?? openNew)}
      {usage.length > 0 && <UsageCard lines={usage} open={usageOpen} onOpenChange={setUsageOpen} />}
    </>
  )
  const changed =
    change !== null || local !== null || here !== null || done || closed.length > 0 || earlier.length > 0 || shipping || usage.length > 0
  return (
    <div className={s.outputs}>
      <div className={telling && changed ? s.outputsWide : telling ? s.outputsAlone : s.outputsChanged}>
        {telling && (
          <WhatItMade
            story={made.story}
            shots={made.shots}
            checked={made.checked}
            unverified={made.unverified}
            {...(looksAction === undefined ? {} : { looksAction })}
            text={{ story: text.story(task.kind === 'change' || task.changes.length > 0 || task.files.length > 0) }}
          />
        )}
        {changed && <aside className={telling ? s.side : s.sideAlone}>{side}</aside>}
      </div>
    </div>
  )
}

/** What a repository with no pull request needs before one can open, in a task of several: by its remote, nothing where it has all of it. */
const needsOf = (repo: ThreadSnapshot['task']['here'][number]): { needs?: string } =>
  repo.remote == null
    ? { needs: text.onlyHere }
    : !repo.remote.pushed
      ? { needs: text.notPushed }
      : repo.remote.ahead !== null && repo.remote.ahead > 0
        ? { needs: text.unpushed(repo.remote.ahead) }
        : {}

/** The host a new pull request's page is on, by its name: the project's own host where it is that one, else as its address says. */
const hostOfPage = (url: string, host: ThreadSnapshot['host']): { host?: string } => {
  const name = (() => {
    try {
      return new URL(url).hostname
    } catch {
      return ''
    }
  })()
  if (host !== null && name !== '' && host.webUrl.includes(name)) return { host: host.name }
  const known = PAGE_HOSTS.find(([pattern]) => pattern.test(name))
  return known === undefined ? {} : { host: known[1] }
}

const PAGE_HOSTS: ReadonlyArray<readonly [RegExp, string]> = [
  [/^github\.com$/, 'GitHub'],
  [/(^|\.)gitlab\./, 'GitLab'],
  [/^bitbucket\.org$/, 'Bitbucket'],
  [/^codeberg\.org$/, 'Codeberg'],
  [/(^|\.)gitea\./, 'Gitea'],
  [/(^|\.)forgejo\./, 'Forgejo'],
]

/**
 * A task's pull requests as its outputs show them: in each of its
 * repositories the latest, the open one else the newest, and the earlier
 * ones of its rounds of work before it, newest first.
 */
export const latestOf = (changes: ReadonlyArray<ChangeSummary>) => {
  // By the change each belongs to, where the task has several in a repository; else by repository, as before.
  const byRepository = new Map<string, Array<ChangeSummary>>()
  for (const change of changes) {
    const where = change.change?.id ?? change.slug ?? change.repository
    byRepository.set(where, [...(byRepository.get(where) ?? []), change])
  }
  const latest = [...byRepository.values()].flatMap((all) => {
    const one = all.find((change) => change.state === 'open') ?? all.at(-1)
    return one === undefined ? [] : [one]
  })
  return { latest, earlier: changes.filter((change) => !latest.includes(change)).toReversed() }
}

/** A pull request as its change's line names it: the change's name, where the task has several, else its repository. */
const labelOf = (change: ChangeSummary) => change.change?.name ?? nameOf(change.repository)

/** Whether a task has outputs to show: a pull request, or anything changed or committed on its branch. */
export const hasOutputs = ({ task }: ThreadSnapshot) =>
  task.changes.length > 0 || task.files.length > 0 || task.commits > 0 || task.here.length > 0 || task.merged.length > 0

/**
 * Whether its Outputs face has anything to show: what it changed, or, for
 * work that changed nothing in git, as a prototype in its scratch folder,
 * its pictures. One that only said what it found says nothing changed: its
 * answer is in the conversation.
 */
export const hasOutputsToShow = (snapshot: ThreadSnapshot) =>
  hasOutputs(snapshot) || (snapshot.task.kind !== 'review' && outcomeOf(snapshot).shots.length > 0)
