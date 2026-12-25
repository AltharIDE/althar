import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type FakeCheck, type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { FakeAgentOptions } from '@althar/provider-adapters/testing'
import { assert } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../src/workflow/changes/changes'
import type { IdleOptions } from '../../src/store/instance/config'
import { Connections } from '../../src/connections/connections'
import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import { Policies } from '../../src/policy/policies'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { fakeConnectors, HOST, notices, runtime, turns, until } from './support'

/* What the conflicts tests share: the runtime they run on, git, a host that reports conflicts, and what they read back. */

/** A lead that has left something running is done a moment after, not half a minute: a test doesn't wait that long. */
export const runtimeWith = (
  services: { readonly github?: FakeService } = {},
  idle: IdleOptions = {},
  /** How long checks may run before Althar gives up on them; its own default unless a test says. */
  checksStuck?: Duration.Duration,
  agent: FakeAgentOptions = {},
  /** How long a look that heard checks fail has to tell the lead before the card says nobody is on them. */
  checksTold?: Duration.Duration,
  /** The person's zone, as each turn is made: the computer's unless a test says. */
  zone?: () => string,
) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(':memory:', agent, {
        connectors: fakeConnectors(services),
        listenEvery: Duration.millis(100),
        idle: { quiet: Duration.millis(300), ...idle },
        ...(checksStuck === undefined ? {} : { checksStuck }),
        ...(checksTold === undefined ? {} : { checksTold }),
        ...(zone === undefined ? {} : { zone }),
      }),
    ),
  )

export const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd, stdio: 'pipe' })
    .toString()
    .trim()

/** Whether git's merge of two commits in a repository conflicts, as a host works it out. */
export const conflictsIn = (cwd: string, into: string, from: string) => {
  try {
    git(cwd, 'merge-tree', '--write-tree', into, from)
    return false
  } catch {
    return true
  }
}

/** Commits a change to the file the lead's `[lead:edit]` writes, on the repository's `main`: the default branch moves on. */
export const moveMainOn = (root: string, text = 'rate limits\n') => {
  writeFileSync(join(root, 'change.txt'), text)
  git(root, 'add', '.')
  git(root, 'commit', '-q', '-m', 'Limit rates')
}

/** Opens the repository as a project, with the rule on, as it is unless the person turns it off, or off, and asks its coordinator for a change. */
export const ask = (working: string, body: string, resolveConflicts: boolean) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    if (!resolveConflicts) yield* (yield* Policies).set(project.projectId, { resolveConflicts: false }, (yield* Instance).personId)
    const threadId = yield* coordinator.thread(project.projectId)
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    return project.projectId
  })

export const cards = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

/** The task's card now: where it stands, the step it is on, and why the lead handed a round back, if it did. */
export const cardOf = (projectId: string) =>
  Effect.map(cards(projectId), ([card]) => ({ phase: card?.phase, step: card?.step, handedBack: card?.handedBack ?? null }))

/** Whether the task's lead is in a turn Althar sent: not, between turns, waiting on what it left running. */
export const inTurn = (threadId: string) =>
  Effect.map(
    Effect.flatMap(Sessions, (sessions) => sessions.running(threadId)),
    (running) => Option.exists(running, (session) => session.turnRunning),
  )

/** The task's worktree, by its repository's slug. */
export const worktreeOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [worktree] = yield* sql<{ slug: string; path: string }>`
      SELECT b.slug, w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id WHERE w.task_id = ${taskId}`
    return { slug: worktree?.slug ?? '', path: worktree?.path ?? '' }
  })

/** Merges the task's branch here at its head now, as the person's press does. */
export const mergeHere = (taskId: string) =>
  Effect.gen(function* () {
    const { slug, path } = yield* worktreeOf(taskId)
    return yield* (yield* Changes).mergeHere(taskId, [{ repository: slug, head: git(path, 'rev-parse', 'HEAD') }])
  })

export const cantOf = (error: unknown) => {
  const said = error as { readonly _tag?: string; readonly why?: string; readonly detail?: string }
  return [said._tag, said.why, said.detail]
}

export const rounds = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ state: string; attempt: number; url: string | null; pushedHead: string | null }>`
      SELECT state, attempt, pull_request_url AS url, pushed_head FROM conflict_resolutions WHERE task_id = ${taskId} ORDER BY created_at`,
  )

/** What the lead was asked, in the task's thread. */
export const asked = (threadId: string) =>
  Effect.map(
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} ORDER BY sequence`,
    ),
    (rows) => rows.map((row) => row.body).filter((body) => body.includes('Bring the branch up to date')),
  )

/**
 * Everything the lead's thread was given and did, in order, for a test's failure to say what it saw: each input, when,
 * from what command and what that command recorded, in full; each step of the task's rounds, whose asks say what asked
 * the lead (`by`, and since when one given a place waited); each of the lead's sessions and turns; and `prompts`, each
 * prompt the fake lead received, in full. `marks` are the test's own moments (a restart, a task stopped), so each can be
 * placed among them.
 */
export const story = (
  taskId: string,
  threadId: string,
  marks: ReadonlyArray<{ readonly at: string; readonly what: string }> = [],
  prompts: ReadonlyArray<{ readonly agentId: string; readonly at: string; readonly text: string }> = [],
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const inputs = yield* sql<{
      sequence: number
      acceptedAt: string
      state: string
      disposition: string
      origin: string
      body: string
      recorded: string | null
    }>`
      SELECT i.sequence, i.accepted_at, i.state, i.disposition, i.input_origin AS origin, i.body,
        (SELECT group_concat(e.type || ' ' || e.aggregate_type || ' ' || e.payload, ' | ') FROM record_events e WHERE e.command_id = i.command_id) AS recorded
      FROM user_inputs i WHERE i.thread_id = ${threadId} ORDER BY i.sequence`
    const rounds = yield* sql<{ occurredAt: string; type: string; payload: string }>`
      SELECT e.occurred_at, e.type, e.payload FROM record_events e
      WHERE e.aggregate_type = 'conflict_resolution' AND e.aggregate_id IN (SELECT id FROM conflict_resolutions WHERE task_id = ${taskId})
      ORDER BY e.sequence`
    const sessions = yield* sql<Record<string, unknown>>`SELECT * FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY rowid`
    const deliveries = yield* sql<{
      id: string
      state: string
      origin: string
      requestedAt: string
      endedAt: string | null
      inputs: string | null
    }>`
      SELECT d.id, d.state, d.origin, d.requested_at, d.ended_at,
        (SELECT group_concat(u.sequence) FROM turn_delivery_inputs t JOIN user_inputs u ON u.id = t.user_input_id WHERE t.delivery_id = d.id) AS inputs
      FROM turn_deliveries d WHERE d.thread_id = ${threadId} ORDER BY d.requested_at`
    return {
      marks,
      prompts,
      inputs,
      rounds,
      deliveries,
      sessions: sessions.map((one) =>
        Object.fromEntries(Object.entries(one).filter(([key]) => /^(id|state|agentId|startedAt|endedAt|createdAt|updatedAt)$/.test(key))),
      ),
    }
  })

/**
 * That the lead was asked `times` times in the task's thread. Asked otherwise, it fails saying what the thread was given
 * and when, each step of the task's rounds and each turn, short enough for the flaky issue, and writes the whole story to
 * stderr, which the job's log keeps even where a retry passes: an ask that was sent with no step of its round saying so
 * shows there too.
 */
export const askedTimes = (taskId: string, threadId: string, times: number, what: string) =>
  Effect.gen(function* () {
    const notes = yield* asked(threadId)
    if (notes.length === times) return
    const told = yield* story(taskId, threadId)
    const short = (at: string) => at.slice(11, 23)
    const summary = [
      `The lead was asked ${notes.length} times, not ${times}.`,
      `Inputs: ${told.inputs.map((one) => `#${one.sequence} ${short(one.acceptedAt)} ${one.state} ${one.origin} ${one.body.includes('Bring the branch up to date') ? 'the ask' : 'other'}: ${one.body.slice(0, 80)}`).join('; ')}.`,
      `Rounds: ${told.rounds.map((one) => `${short(one.occurredAt)} ${one.type} ${one.payload}`).join('; ')}.`,
      `Turns: ${told.deliveries.map((one) => `${short(one.requestedAt)}–${one.endedAt === null ? '' : short(one.endedAt)} ${one.state} inputs ${one.inputs ?? '-'}`).join('; ')}.`,
    ].join('\n')
    process.stderr.write(`\n${what}:\n${summary}\n${JSON.stringify(told, null, 1)}\n`)
    assert.fail(`${summary}\nThe whole story is on stderr, in the job's log.`)
  })

/** What the lead's brief says Althar pushes for it, where the project has it resolve conflicts. */
export const PUSHED_FOR_IT =
  "Commit the merge as soon as the conflicts are settled and the quick checks pass, and don't end your turn with it uncommitted or while you wait on something running in the background: Althar looks at the branch when your turn ends. If the full test suites then find something, fix it in one follow-up commit on top of the merge. On a pull request, Althar pushes that merge itself once you commit it, with that one fix if you made it, and then a fix you commit on top when Althar tells you its checks failed, as one commit. Nothing else you commit is pushed for you, and you still never push."

/** The lead's brief: its first turn. */
export const briefOf = (threadId: string) => Effect.map(turns(threadId), (all) => all[0]?.prompt ?? '')

export const titled = (threadId: string, start: string) =>
  until(notices(threadId), (all) => all.some((notice) => notice.title?.startsWith(start) === true))

/** The task's own say on its lead resolving conflicts, as its menu sets it. */
export const taskSays = (taskId: string, resolveConflicts: boolean | null) =>
  Effect.gen(function* () {
    const envelope = yield* Runtime.envelope('task.set_conflicts', { taskId, resolveConflicts })
    yield* (yield* Changes).setResolveConflicts({ envelope, taskId, resolveConflicts })
  })

export type Checks = ReadonlyArray<FakeCheck>
export const PASSED: Checks = [{ name: 'test', state: 'passed' }]
export const RUNNING: Checks = [{ name: 'test', state: 'running' }]
export const FAILED: Checks = [{ name: 'test', state: 'failed', log: 'FAIL limit.test.ts' }]

/** Whether a commit the host has holds what the default branch moved on with: the resolution, or after it. */
export const holdsMain = (bare: string, sha: string) => {
  try {
    return git(bare, 'show', `${sha}:change.txt`).includes('rate limits')
  } catch {
    return false
  }
}
/** Whether a commit the host has holds the fix the lead made on top of a merge, with it (`[lead:resolve-fix]`). */
export const holdsTestsFix = (bare: string, sha: string) => {
  try {
    git(bare, 'cat-file', '-e', `${sha}:tests.txt`)
    return true
  } catch {
    return false
  }
}
/** Whether a commit the host has holds the lead's fix for its checks. */
export const holdsFix = (bare: string, sha: string) => {
  try {
    git(bare, 'cat-file', '-e', `${sha}:fixed.txt`)
    return true
  } catch {
    return false
  }
}

/** The task's branch where the host has it: the one branch of Althar's there, whatever the task is called. */
export const taskBranch = (bare: string) => {
  try {
    return git(bare, 'for-each-ref', '--format=%(refname:short)', 'refs/heads/althar/').split('\n')[0] || null
  } catch {
    return null
  }
}

/**
 * A GitHub whose pull request conflicts when the bare repository's `main`
 * and the task's branch do, with the checks it runs on each commit.
 */
export const hostOf = (
  bare: string,
  checks: (sha: string) => Checks | undefined = () => undefined,
  /** Each time the host says the pull request conflicts. */
  conflicting: () => void = () => {},
  more: {
    /** What the host's calls wait for, by method, as `makeFakeService` takes it. */
    readonly waitsFor?: (method: string) => Effect.Effect<void>
    /** What the host says of conflicts instead of working it out, as a host out of date does. */
    readonly says?: () => boolean | undefined
    /** The branch the pull request goes into, where it isn't main (ADR-093). */
    readonly into?: string
    /** Where its branches are pushed, where it isn't the bare repository's path: its address as a URL, say. */
    readonly pushUrl?: string
  } = {},
) => {
  const tip = () => {
    const branch = taskBranch(bare)
    try {
      return branch === null ? null : git(bare, 'rev-parse', branch)
    } catch {
      return null
    }
  }
  const github = makeFakeService({
    pushUrl: () => more.pushUrl ?? bare,
    headOf: tip,
    conflictsOf: () => {
      const said = more.says?.()
      if (said !== undefined) return said
      const branch = taskBranch(bare)
      if (branch === null || tip() === null) return undefined
      const conflicts = conflictsIn(bare, more.into ?? 'main', branch)
      if (conflicts) conflicting()
      return conflicts
    },
    checksFor: (_, sha) => checks(sha),
    ...(more.waitsFor === undefined ? {} : { waitsFor: more.waitsFor }),
  })
  github.addRepository(['meridian', 'api'])
  return github
}

export const connect = Effect.gen(function* () {
  const connections = yield* Connections
  const instance = yield* Instance
  return yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
})

/** The default branch moves on where the host has it, conflicting with what the task changed. */
export const moveHostMainOn = (working: string, bare: string, text?: string) => {
  moveMainOn(working, text)
  git(working, 'push', '-q', bare, 'main')
}

/** A task that ends in a pull request, with the rule on, as the lead's markers say: its card once the pull request is open. */
export const opened = (working: string, markers: string, resolveConflicts = true) =>
  Effect.gen(function* () {
    yield* connect
    const projectId = yield* ask(
      working,
      `Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit] ${markers}`,
      resolveConflicts,
    )
    const [task] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change !== null)
    return { projectId, taskId: task?.taskId ?? '', threadId: task?.threadId ?? '' }
  })

/** Every input the lead was given in the thread. */
export const given = (threadId: string) =>
  Effect.map(
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} ORDER BY sequence`,
    ),
    (rows) => rows.map((row) => row.body),
  )

/**
 * Until the lead has committed the merge in the task's worktree: it is working still, as `[lead:resolve-hold]` does. Committed
 * means git is done with it: the merge commit is HEAD and git no longer has a merge under way, which it says a moment after.
 */
export const mergedHere = (taskId: string) =>
  Effect.gen(function* () {
    const { path } = yield* worktreeOf(taskId)
    const merging = () => {
      try {
        git(path, 'rev-parse', '-q', '--verify', 'MERGE_HEAD')
        return true
      } catch {
        return false
      }
    }
    yield* until(
      Effect.sync(() => [git(path, 'rev-list', '--parents', '-n', '1', 'HEAD').split(' ').length === 3 && !merging()]),
      ([done]) => done === true,
    )
  })

/** Until the lead has committed its fix for the checks in the task's worktree: it is working still, as `[lead:fix-hold]` does. */
export const fixedHere = (taskId: string) =>
  Effect.gen(function* () {
    const { path } = yield* worktreeOf(taskId)
    yield* until(
      Effect.sync(() => [holdsFix(path, 'HEAD')]),
      ([fixed]) => fixed === true,
    )
  })
