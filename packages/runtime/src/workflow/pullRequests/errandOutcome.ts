import type { ChangeRequest, CodeHost, Release, Run } from '@althar/connectors'
import { Effect } from 'effect'

import { placeOf, repositoryOf, viaHost } from './coordinatorPullRequests'
import { type Happened, labelOf, type SaidStep } from '../../connections/errands/errandNotes'
import { errandTaskPulls } from './errandTask'
import { stepReceipt } from '../../connections/errands/errandReceipts'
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
 * seen (an older version's held step, not taken); `ended`, it can't go on, with what the person can do; `yours`, it waits
 * on something only the person can do on the host (`key`, what it is, to say it once); `not`, none of these,
 * which is all a read that proves less, or fails, can say.
 */
export type Now =
  | { readonly state: 'done' | 'met'; readonly happened: Happened }
  | { readonly state: 'ended'; readonly happened: Happened; readonly can: string }
  | { readonly state: 'yours'; readonly happened: Happened; readonly can: string; readonly key: string }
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

/** Its task's pull requests, as their hosts have them now; none where there is none, or one couldn't be read. */
const taskPulls = (projectId: string, taskId: string, errandId: string) =>
  errandTaskPulls(projectId, taskId, errandId).pipe(Effect.orElseSucceed(() => []))

/** Several names as people say them: #5 and #30. */
const listed = (links: ReadonlyArray<{ readonly label: string }>) =>
  links.length < 2
    ? (links[0]?.label ?? '')
    : `${links
        .slice(0, -1)
        .map((one) => one.label)
        .join(', ')} and ${links.at(-1)!.label}`

/**
 * The kinds of wait, as older versions kept them, a pull request read now proves: by name, never by a word inside one
 * ("not_merged" is not a merge). A kind of today's is its watcher's to read, and never one of these, but `task_merged`.
 */
const OPENED = ['pull_request_opened', 'pr_opened', 'pull_request_open', 'opened', 'open']
const MERGED = ['merged', 'pr_merged', 'pull_request_merged', 'task_merged']

/**
 * A merge: done where its pull request merged, each of its task's where it names only the task; ended where it was closed. Met where it is open, not a draft, and every wait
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
      if (task !== undefined) {
        const pulls = yield* taskPulls(projectId, task, errandId)
        // Several merge one after another: done once all are in, and until then none of them says more.
        if (pulls.length > 1) {
          if (pulls.some((one) => one.change.state !== 'merged')) return NOT
          const links = pulls.map((one) => pullSaid(one.change))
          return done(`${listed(links)} merged already`, links)
        }
        change = pulls[0]?.change ?? null
      }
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
    /** A task's merge in this tag's repository, once all the task's pull requests are in: the last, where it has several there. */
    const landed = (taskId: string) =>
      Effect.gen(function* () {
        const pulls = yield* taskPulls(projectId, taskId, errandId)
        if (pulls.some((one) => one.change.state !== 'merged')) return null
        return pulls.findLast((one) => one.host.product === host.product && one.repository.path.join('/') === where) ?? null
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
      const pull =
        task === undefined ? undefined : (yield* taskPulls(projectId, task, errandId)).find((one) => one.change.state === 'closed')
      if (pull !== undefined) {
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

/** A run that stopped, as the person reads it: "the release run on v0.11.0 failed", linked to the run. */
const stoppedSaid = (run: Run, tag: string) => {
  const label = `${run.name} run on ${tag}`
  return {
    said: `the ${label} ${run.state === 'cancelled' ? 'was cancelled' : 'failed'}`,
    links: run.url === null ? [] : [{ label, url: run.url }],
    can: run.state === 'cancelled' ? 'Start it again, then ask again.' : 'Rerun its failed jobs, then ask again.',
  }
}

/** Where a release step's repository is: the part of its target before " tag " or " release ". */
const whereOf = (step: KeptStep) => step.target.split(/ tag | release /)[0]

/** What an approval step asks of a tag's runs: its workflow, by name, and the gate, where it names one. */
export const approvalOf = (request: Readonly<Record<string, unknown>>) => {
  const named = (value: unknown) => (typeof value === 'string' && value.trim() !== '' ? value.trim().toLowerCase() : null)
  return { tag: typeof request.tag === 'string' ? request.tag : null, workflow: named(request.workflow), gate: named(request.gate) }
}

/**
 * The gate an approval step waits for, where a run waits on it now: the newest run of its workflow, and the gate it names
 * (any, where it names none). An approval kept without its workflow, as older versions kept one, has none: another
 * workflow's gate is never its own, so it wakes no one and waits for its release to be out.
 */
export const waitingGate = (runs: ReadonlyArray<Run>, asked: ReturnType<typeof approvalOf>) => {
  if (asked.workflow === null) return undefined
  const [run] = runs.filter((one) => one.name.toLowerCase() === asked.workflow)
  const gate = run?.gates.find((one) => asked.gate === null || one.name.toLowerCase() === asked.gate)
  return run === undefined || gate === undefined ? undefined : { run, gate }
}

/**
 * An approval of a run on a tag. Due (not) while its workflow's run waits on its gate and the account may give it; the
 * person's own (`yours`) where only they, or another reviewer, can. Done where the release is out, or its workflow's newest
 * run passed: nothing waits for the approval any more, as approve_release_run's own read says. Ended where that run failed
 * or was cancelled. A tag's other runs (tests, a tap) say nothing of it, so an approval that names no workflow is read
 * as done only once its release is out.
 */
const approveNow = (projectId: string, step: KeptStep) =>
  Effect.gen(function* () {
    const asked = approvalOf(JSON.parse(step.request) as Record<string, unknown>)
    if (asked.tag === null) return NOT
    const tag = asked.tag
    const { host, repository } = yield* repositoryOf(projectId, whereOf(step))
    if (host.releasing === 'tag') return NOT
    const runs = yield* viaHost(host.runs(repository, tag))
    const waiting = waitingGate(runs, asked)
    if (waiting !== undefined) {
      if (waiting.gate.approvable) return NOT
      const label = `${waiting.run.name} run on ${tag}`
      return {
        state: 'yours',
        key: `${waiting.run.id}/${waiting.gate.id}`,
        happened: {
          said: `the ${label} waits for ${waiting.gate.name}, which Althar’s account can’t approve`,
          links: waiting.gate.url === null ? [] : [{ label, url: waiting.gate.url }],
        },
        can: 'Approve it on the host; the errand goes on once it is.',
      } as const
    }
    const release = yield* viaHost(host.release(repository, tag))
    if (isOut(host, release)) return done(`${tag} is published already`, releaseLink(tag, release))
    if (asked.workflow === null) return NOT
    const run = runs.find((one) => one.name.toLowerCase() === asked.workflow)
    if (run === undefined || run.state === 'queued' || run.state === 'running') return NOT
    if (run.state === 'passed')
      return done(
        `the ${run.name} run on ${tag} went through already`,
        run.url === null ? [] : [{ label: `${run.name} run on ${tag}`, url: run.url }],
      )
    if (run.state !== 'failed' && run.state !== 'cancelled') return NOT
    const said = stoppedSaid(run, tag)
    return ended(said.said, said.can, said.links)
  })

/**
 * Publishing a tag's release: done where it is out already, as 0.10.0 was while its errand waited for a draft. Never ended
 * by a run: which of a tag's runs drafts the release isn't known here, and a failed test run says nothing of it. One whose
 * release run failed ends with its approval, where the errand has one; otherwise its quiet note says it waits, once.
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
    return isOut(host, release) ? done(`${tag} is published already`, releaseLink(tag, release)) : NOT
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
      const step = steps[at]!
      // Another watcher's, or its own call is under way or its answer lost: execute reads it back and finishes it, never this.
      if (stop(step) || (yield* stepReceipt(projectId, step)) !== undefined) {
        next = NOT
        break
      }
      next = yield* stepNow(projectId, errandId, step)
      if (next.state !== 'done') break
      done.push({ key: step.stepKey, happened: next.happened })
    }
    return { done, at, next }
  })
