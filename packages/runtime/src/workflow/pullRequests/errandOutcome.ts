import type { ChangeRequest, CodeHost, Release, Run } from '@althar/connectors'
import { Effect } from 'effect'

import { placeOf, repositoryOf, viaHost } from './coordinatorPullRequests'
import { type Happened, labelOf, type SaidStep } from '../../connections/errands/errandNotes'
import { errandTaskPull } from './errandTask'
import { taskForWait } from '../../connections/errands/errandTaskWaits'
import { errandWaitKinds } from '../../connections/errands/errandWaits'

/*
 * What has become of an errand's step, read from the host now, whatever its waits say: the goal it serves met another way (the
 * release published, the tag on its commit, the pull request merged), or out of reach (its run failed or was cancelled, the
 * pull request closed, the tag taken on another commit). An errand that only watched for its one event waited on 0.10.0's
 * draft for a week after 0.10.0 was published; read this way, it closes the first time it looks.
 */

interface Wait {
  readonly kind: string
  readonly target: string
}

/** A step as its errand keeps it. */
export interface KeptStep {
  readonly stepKey: string
  readonly tool: string
  readonly target: string
  readonly taskId: string | null
  readonly says: string | null
  readonly request: string
  readonly waits: string
}

/**
 * Where a step stands, read now: `done`, its goal met already, by whoever; `met`, every one of its waits come, by what was
 * seen (an older version's held step, not taken); `ended`, it can't go on, with what the person can do; `not`, none of these,
 * which is all a read that proves less, or fails, can say.
 */
export type Now =
  | { readonly state: 'done' | 'met'; readonly happened: Happened }
  | { readonly state: 'ended'; readonly happened: Happened; readonly can: string }
  | { readonly state: 'not' }

const NOT: Now = { state: 'not' }

const done = (said: string, links: Happened['links'] = []): Now => ({ state: 'done', happened: { said, links } })
const ended = (said: string, can: string, links: Happened['links'] = []): Now => ({ state: 'ended', happened: { said, links }, can })

const waitsOf = (step: KeptStep) => JSON.parse(step.waits) as ReadonlyArray<Wait>
const kindOf = (wait: Wait) => wait.kind.toLowerCase().replace(/[-\s]+/g, '_')
const short = (commit: string) => commit.slice(0, 8)

/** A pull request as people say it, linked: #957. */
const pullSaid = (change: { readonly url: string; readonly number: number }) =>
  labelOf(change.url) ?? { label: `#${change.number}`, url: change.url }

/**
 * The task a name means: a task:<slug>, a slug or id, or (in a record kept before steps were bound) a branch's last part,
 * as "… pull request from althar/release-prep".
 */
const taskOf = (projectId: string, name: string | null | undefined) =>
  Effect.gen(function* () {
    if (name === null || name === undefined) return undefined
    const bare = name.startsWith('task:') ? name.slice(5) : name
    const slug = /([a-z0-9-]+)\s*$/.exec(bare.split('/').pop() ?? '')?.[1] ?? bare
    return ((yield* taskForWait(projectId, bare)) ?? (yield* taskForWait(projectId, slug)))?.id
  })

/** Its task's pull request, as the host has it now; null where there is none, or none to tell from another. */
const taskPull = (projectId: string, taskId: string, errandId: string) =>
  errandTaskPull(projectId, taskId, errandId).pipe(Effect.orElseSucceed(() => null))

/**
 * The kinds of wait, as older versions kept them, a pull request read now proves: by name, never by a word inside one
 * ("not_merged" is not a merge). A kind of today's is its watcher's to read, and never one of these, but `task_merged`.
 */
const OPENED = ['pull_request_opened', 'pr_opened', 'pull_request_open', 'opened', 'open']
const MERGED = ['merged', 'pr_merged', 'pull_request_merged', 'task_merged']

/**
 * A merge: done where its pull request merged; ended where it was closed. Met where it is open, not a draft, and every wait
 * of the step is an opening of that same pull request: named by its link, number or branch, or by the task it is of. A wait
 * on its checks, its review, or another pull request, an open one doesn't prove.
 */
const mergeNow = (projectId: string, errandId: string, step: KeptStep) =>
  Effect.gen(function* () {
    let change: ChangeRequest | null = null
    let task: string | undefined
    if (/^https?:\/\//.test(step.target)) {
      const place = yield* placeOf(projectId, step.target)
      change = yield* viaHost(place.host.change(place.repository, place.number))
    } else {
      task = (yield* taskOf(projectId, step.taskId)) ?? (yield* taskOf(projectId, step.target))
      if (task !== undefined) change = (yield* taskPull(projectId, task, errandId))?.change ?? null
    }
    if (change === null) return NOT
    const link = pullSaid(change)
    if (change.state === 'merged') return done(`${link.label} merged already`, [link])
    if (change.state === 'closed') return ended(`${link.label} was closed without merging`, 'Reopen it and ask again.', [link])
    if (change.draft) return NOT
    const names = new Set([change.url, `#${change.number}`, String(change.number), change.source].map((one) => one.toLowerCase()))
    const waits = waitsOf(step)
    for (const wait of waits) {
      if (!OPENED.includes(kindOf(wait))) return NOT
      const target = wait.target.trim().toLowerCase()
      if (names.has(target)) continue
      if (task === undefined || (yield* taskOf(projectId, wait.target)) !== task) return NOT
    }
    return waits.length === 0 ? NOT : ({ state: 'met', happened: { said: `${link.label} is open`, links: [link] } } as const)
  })

/** A commit named as one, not a branch that moves: a task's landed merge, or a hash. */
const fixed = (named: string) => named.startsWith('task:') || /^[0-9a-f]{7,64}$/i.test(named)

/**
 * A tag: done only where the tag is on the commit the step asks for, as push_tag proves it: a task's landed merge commit,
 * once the host says which; a commit or branch named; or, named none, the default branch's head. An errand kept by an older
 * version as "tag it once <task> merged", naming no commit, asks for that merge's commit. Ended where the tag is on another
 * commit than a fixed one asked for (push_tag would refuse to move it), or the merge it waits for was closed. Met where it
 * isn't tagged and every wait is a merge of a task whose pull request merged.
 */
const tagNow = (projectId: string, errandId: string, step: KeptStep) =>
  Effect.gen(function* () {
    const request = JSON.parse(step.request) as { tag?: unknown; commit?: unknown; move?: unknown; delete?: unknown }
    // Moving or deleting a tag can't be told from the tag being there.
    if (typeof request.tag !== 'string' || request.move === true || request.delete === true) return NOT
    const name = request.tag
    const { host, repository } = yield* repositoryOf(projectId, step.target.split(' tag ')[0])
    const where = repository.path.join('/')
    const named = typeof request.commit === 'string' && request.commit.trim() !== '' ? request.commit.trim() : null
    const waits = waitsOf(step)
    const landed = (taskId: string) =>
      Effect.gen(function* () {
        const pull = yield* taskPull(projectId, taskId, errandId)
        if (pull?.change.state !== 'merged' || pull.host.product !== host.product || pull.repository.path.join('/') !== where) return null
        return pull
      })
    /** The commit a task's merge landed: undefined until the host says which, as push_tag refuses to guess. */
    const landedCommit = (task: string) =>
      Effect.gen(function* () {
        const id = yield* taskOf(projectId, task)
        return id === undefined ? undefined : ((yield* landed(id))?.change.mergeCommit ?? undefined)
      })
    const tag = yield* viaHost(host.tag(repository, name))
    if (tag !== null) {
      const legacy =
        named === null ? waits.find((wait) => MERGED.includes(kindOf(wait)) && !errandWaitKinds.includes(wait.kind)) : undefined
      const wanted =
        named?.startsWith('task:') === true
          ? yield* landedCommit(named)
          : named !== null
            ? yield* viaHost(host.commitOf(repository, named))
            : legacy !== undefined
              ? yield* landedCommit(legacy.target)
              : yield* viaHost(host.commitOf(repository, repository.defaultBranch))
      // One Althar can't tell yet: not what was asked for, and the step stays.
      if (wanted === undefined) return NOT
      const link = tag.url === null ? [] : [{ label: name, url: tag.url }]
      if (tag.commit === wanted) return done(`${name} is tagged already`, link)
      // On another commit than one that doesn't move: push_tag won't move it unasked, so the step can't go on as it is.
      if ((named !== null && fixed(named)) || legacy !== undefined)
        return ended(`${name} is on ${short(tag.commit)} already, not on ${short(wanted)}`, 'Ask to move it, if it belongs there.', link)
      return NOT
    }
    // The merge it waits for won't come: its pull request was closed.
    for (const wait of waits) {
      if (!MERGED.includes(kindOf(wait))) continue
      const task = yield* taskOf(projectId, wait.target)
      const pull = task === undefined ? null : yield* taskPull(projectId, task, errandId)
      if (pull?.change.state === 'closed') {
        const link = pullSaid(pull.change)
        return ended(`${link.label} was closed without merging`, 'Ask again once it merges.', [link])
      }
    }
    if (waits.length === 0 || !waits.every((wait) => MERGED.includes(kindOf(wait)))) return NOT
    let seen: Happened | undefined
    for (const wait of waits) {
      const task = yield* taskOf(projectId, wait.target)
      const pull = task === undefined ? null : yield* landed(task)
      if (pull === null) return NOT
      const link = pullSaid(pull.change)
      seen = { said: `${link.label} merged`, links: [link] }
    }
    return seen === undefined ? NOT : ({ state: 'met', happened: seen } as const)
  })

/** A release out: published from its draft, or, on a host with no drafts, made. */
const isOut = (host: CodeHost, release: Release | null) =>
  release !== null && (release.state === 'published' || (host.releasing === 'made' && release.state !== 'tagged'))

const releaseLink = (tag: string, release: Release | null) => (release?.url == null ? [] : [{ label: tag, url: release.url }])

/**
 * The runs on a tag as they end: the newest of each workflow, since an older one a newer one superseded says nothing.
 * `going` where one is queued, running or waits on a gate; else which passed and which didn't.
 */
const runsOn = (runs: ReadonlyArray<Run>) => {
  const newest = new Map<string, Run>()
  for (const run of runs) if (!newest.has(run.name)) newest.set(run.name, run)
  const last = [...newest.values()]
  return {
    any: last.length > 0,
    going: last.some((run) => run.state === 'queued' || run.state === 'running' || run.gates.length > 0),
    passed: last.filter((run) => run.state === 'passed'),
    stopped: last.filter((run) => run.state === 'failed' || run.state === 'cancelled'),
  }
}

/** A run that stopped, as the person reads it: "the release run on v0.11.0 failed", linked to the run. */
const stoppedSaid = (run: Run, tag: string, after = '') => {
  const label = `${run.name} run on ${tag}`
  const said = `the ${label} ${run.state === 'cancelled' ? 'was cancelled' : 'failed'}${after}`
  return {
    said,
    links: run.url === null ? [] : [{ label, url: run.url }],
    can: run.state === 'cancelled' ? 'Start it again, then ask again.' : 'Rerun its failed jobs, then ask again.',
  }
}

/** Where a release step's repository is: the part of its target before " tag " or " release ". */
const whereOf = (step: KeptStep) => step.target.split(/ tag | release /)[0]

/**
 * An approval of a run on a tag: due (not) while a run waits on its gate; done where the release is out, or the run went
 * past it; ended where the run stopped, failed or cancelled, before anything asked for it.
 */
const approveNow = (projectId: string, step: KeptStep) =>
  Effect.gen(function* () {
    const request = JSON.parse(step.request) as { tag?: unknown; gate?: unknown; workflow?: unknown }
    if (typeof request.tag !== 'string') return NOT
    const tag = request.tag
    const { host, repository } = yield* repositoryOf(projectId, whereOf(step))
    if (host.releasing === 'tag') return NOT
    const workflow = typeof request.workflow === 'string' && request.workflow.trim() !== '' ? request.workflow.trim().toLowerCase() : null
    const gate = typeof request.gate === 'string' && request.gate.trim() !== '' ? request.gate.trim().toLowerCase() : null
    const runs = (yield* viaHost(host.runs(repository, tag))).filter((run) => workflow === null || run.name.toLowerCase() === workflow)
    // Something waits on it now: the step is due, and the watcher wakes whoever takes it.
    if (runs.some((run) => run.gates.some((one) => gate === null || one.name.toLowerCase() === gate))) return NOT
    const release = yield* viaHost(host.release(repository, tag))
    if (isOut(host, release)) return done(`${tag} is published already`, releaseLink(tag, release))
    const now = runsOn(runs)
    if (!now.any || now.going) return NOT
    const [stopped] = now.stopped
    if (stopped === undefined) {
      const [passed] = now.passed
      return passed === undefined
        ? ended(`the runs on ${tag} ended without asking for approval`, 'Ask again once it runs again.')
        : done(
            `the ${passed.name} run on ${tag} went through already`,
            passed.url === null ? [] : [{ label: `${passed.name} run on ${tag}`, url: passed.url }],
          )
    }
    // One passed and another stopped: which one waited on the gate isn't known, so it isn't said either way.
    if (now.passed.length > 0) return NOT
    const said = stoppedSaid(stopped, tag)
    return ended(said.said, said.can, said.links)
  })

/**
 * Publishing a tag's release: done where it is out already, as 0.10.0 was while its errand waited for a draft; due (not)
 * while there is a draft; ended where the runs on the tag stopped, failed or cancelled, with no draft.
 */
const publishNow = (projectId: string, step: KeptStep) =>
  Effect.gen(function* () {
    const request = JSON.parse(step.request) as { tag?: unknown }
    if (typeof request.tag !== 'string') return NOT
    const tag = request.tag
    const { host, repository } = yield* repositoryOf(projectId, whereOf(step))
    // Downloads hold files one by one, and a tag alone is the release: neither tells publishing done from the host.
    if (host.releasing !== 'draft' && host.releasing !== 'made') return NOT
    const release = yield* viaHost(host.release(repository, tag))
    if (isOut(host, release)) return done(`${tag} is published already`, releaseLink(tag, release))
    if (release !== null) return NOT
    const now = runsOn(yield* viaHost(host.runs(repository, tag)))
    const [stopped] = now.stopped
    if (!now.any || now.going || stopped === undefined || now.passed.length > 0) return NOT
    const said = stoppedSaid(stopped, tag, ', so no draft came')
    return ended(said.said, said.can, said.links)
  })

/**
 * What has become of a step, read now. A read that fails tells nothing, and is tried again on a later sweep. Any other tool's
 * step is the agent's to read when it takes it.
 */
export const stepNow = (projectId: string, errandId: string, step: KeptStep) =>
  Effect.orElseSucceed(
    step.tool === 'merge_pull_request'
      ? mergeNow(projectId, errandId, step)
      : step.tool === 'push_tag'
        ? tagNow(projectId, errandId, step)
        : step.tool === 'approve_release_run'
          ? approveNow(projectId, step)
          : step.tool === 'publish_release'
            ? publishNow(projectId, step)
            : Effect.succeed(NOT),
    (): Now => NOT,
  )

/** A kept step as the person reads it. */
export const saidOf = (step: KeptStep): SaidStep => ({
  tool: step.tool,
  target: step.target,
  says: step.says,
  request: JSON.parse(step.request) as Record<string, unknown>,
  waits: JSON.parse(step.waits) as SaidStep['waits'],
})

/**
 * An errand's waiting steps read in order: those done already, by whoever, and where the first that isn't stands. `stop` ends
 * the walk at a step whose tool another watcher reads (an open errand's merge is the merge line's).
 */
export const walkSteps = (
  projectId: string,
  errandId: string,
  steps: ReadonlyArray<KeptStep>,
  stop: (step: KeptStep) => boolean = () => false,
) =>
  Effect.gen(function* () {
    const done: Array<{ readonly key: string; readonly happened: Happened }> = []
    let at = 0
    let next: Now = NOT
    for (; at < steps.length; at++) {
      if (stop(steps[at]!)) break
      next = yield* stepNow(projectId, errandId, steps[at]!)
      if (next.state !== 'done') break
      done.push({ key: steps[at]!.stepKey, happened: next.happened })
    }
    if (at < steps.length && stop(steps[at]!)) next = NOT
    return { done, at, next }
  })
